//! A copy of a routine, to make a new one from a routine that works, and the values a run keeps for its later
//! steps (`routine_set`).

use protocol::{NewRoutine, Routine, RoutineInput};

use crate::App;
use crate::notes::Error;

/// How long a copy's name may be: a routine's name, with room for what marks it a copy.
const NAME_MAX: usize = 100;

/// Makes a copy of `routine`, off, with its prompt, schedule, steps, settings and flow view. Its web address is not
/// copied: an address is a secret given to one sender, and a call to it should start the routine it was given for.
pub async fn copy(app: &App, owner: &str, routine: &Routine, name: Option<String>) -> Result<Routine, Error> {
    let Some((_, bot)) = app.hub.bot(&routine.bot).await? else { return Err(Error::Other(anyhow::anyhow!("the routine's bot is gone"))) };
    let name = name.unwrap_or_else(|| {
        let mark = " (copy)";
        let kept: String = routine.name.chars().take(NAME_MAX - mark.chars().count()).collect();
        format!("{kept}{mark}")
    });
    let new = NewRoutine {
        name,
        prompt: routine.prompt.clone(),
        schedule: routine.schedule.clone(),
        timezone: routine.timezone.clone(),
        enabled: Some(false),
        steps: Some(routine.steps.clone()),
        settings: Some(routine.settings.clone()),
        layout: Some(routine.layout.clone()),
        notes: Some(routine.notes.clone()),
    };
    crate::routines::create(app, owner, &bot, &new).await
}

/// Keeps `values` with the run, over its inputs, for the steps after the one that runs; at most `max` values a run
/// keeps this way beside the routine's own inputs. Gives the names kept.
pub async fn keep_values(app: &App, run: &str, values: &[RoutineInput], max: usize) -> anyhow::Result<Vec<String>> {
    let mut conn = app.hub.writer().await;
    let (inputs, routine): (String, String) = sqlx::query_as("SELECT inputs, routine FROM routine_runs WHERE id = ?").bind(run).fetch_one(&mut *conn).await?;
    let mut inputs: Vec<RoutineInput> = serde_json::from_str(&inputs).unwrap_or_default();
    let settings: String = sqlx::query_scalar("SELECT settings FROM routines WHERE id = ?").bind(&routine).fetch_one(&mut *conn).await?;
    let own: Vec<String> = serde_json::from_str::<protocol::RoutineSettings>(&settings).unwrap_or_default().inputs.into_iter().map(|i| i.name).collect();
    let mut kept = vec![];
    for v in values {
        if !crate::routines::input_name_ok(&v.name) {
            anyhow::bail!("{:?} is not a name a step can read as {{{{name}}}}: a letter or _ first, then letters, digits and _.", v.name);
        }
        match inputs.iter_mut().find(|i| i.name == v.name) {
            Some(i) => i.value.clone_from(&v.value),
            None => inputs.push(v.clone()),
        }
        kept.push(v.name.clone());
    }
    let added = inputs.iter().filter(|i| !own.contains(&i.name)).count();
    if added > max {
        anyhow::bail!("A run keeps {max} values of its own at most; this would make {added}.");
    }
    sqlx::query("UPDATE routine_runs SET inputs = ? WHERE id = ?").bind(serde_json::to_string(&inputs)?).bind(run).execute(&mut *conn).await?;
    Ok(kept)
}
