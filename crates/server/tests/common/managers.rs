//! Stand-ins for the password managers' programs: shell scripts that answer as `bw` and `pass-cli` do, and write
//! down every call's arguments and the variables it was given.

use std::path::{Path, PathBuf};

pub const TOTP: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
pub const PROTON_TOKEN: &str = "pst_dogru-jeton-123456789";

fn program(dir: &Path, name: &str, body: &str) -> PathBuf {
    let file = dir.join(name);
    let log = dir.join("calls.txt");
    let script = format!(
        "#!/bin/sh\nprintf 'CALL %s\\n' \"$*\" >> '{log}'\nenv | sed 's/^/ENV /' >> '{log}'\nout() {{ printf '%s' \"$1\"; exit 0; }}\nfail() {{ printf '%s' \"$1\" >&2; exit 1; }}\n{body}\nfail \"unknown: $*\"\n",
        log = log.display()
    );
    std::fs::write(&file, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    file
}

/// One call: its arguments, and the variables it was given (a shell's own left out).
pub struct Call {
    pub args: String,
    pub env: Vec<(String, String)>,
}

pub fn calls(dir: &Path) -> Vec<Call> {
    let text = std::fs::read_to_string(dir.join("calls.txt")).unwrap_or_default();
    let mut out: Vec<Call> = vec![];
    for line in text.lines() {
        if let Some(a) = line.strip_prefix("CALL ") {
            out.push(Call { args: a.to_owned(), env: vec![] });
        } else if let Some(e) = line.strip_prefix("ENV ")
            && let Some((k, v)) = e.split_once('=')
            && !matches!(k, "PWD" | "SHLVL" | "_" | "OLDPWD")
            && let Some(last) = out.last_mut()
        {
            last.env.push((k.to_owned(), v.to_owned()));
        }
    }
    out
}

/// `bw`: signs in with the API key, unlocks with `ana-parola`, and keeps the folder `Botlar` with a login for `url`
/// (by base domain) and one for `tek.ornek.com` alone. While the file [`moved`] names is there, the login reads as
/// moved to another folder.
pub fn bitwarden(dir: &Path, url: &str) -> PathBuf {
    let moved = moved(dir).display().to_string();
    let body = format!(
        r#"a=$(echo "$*" | sed 's/ --nointeraction//')
D="$BITWARDENCLI_APPDATA_DIR"
case "$a" in
  status) if [ -f "$D/in" ]; then out '{{"status":"locked"}}'; else out '{{"status":"unauthenticated"}}'; fi;;
  "login --apikey") [ "$BW_CLIENTSECRET" = "istemci-sirri" ] || fail 'Invalid client'; touch "$D/in"; out 'You are logged in!';;
  "unlock --passwordenv BW_PASSWORD --raw") [ "$BW_PASSWORD" = "ana-parola" ] || fail 'Invalid master password.'; out 'oturum-anahtari';;
esac
[ "$BW_SESSION" = "oturum-anahtari" ] || fail 'Vault is locked.'
case "$a" in
  sync) out 'Syncing complete.';;
  "list folders") out '[{{"id":"klasor-1","name":"Botlar"}},{{"id":"klasor-2","name":"Kişisel"}}]';;
  "list items --folderid klasor-1") out '[{{"id":"oge-1","type":1,"reprompt":0,"login":{{"uris":[{{"uri":"{url}","match":null}},{{"uri":"https://tek.ornek.com","match":1}}]}}}},{{"id":"oge-2","type":1,"reprompt":1,"login":{{"uris":[{{"uri":"https://gizli.example"}}]}}}},{{"id":"oge-3","type":3,"reprompt":0}}]';;
  "get item oge-1") [ -f '{moved}' ] && out '{{"id":"oge-1","type":1,"reprompt":0,"folderId":"klasor-2","deletedDate":null,"login":{{"username":"ayse@example.com","password":"bw-Sifresi-7"}}}}'
    out '{{"id":"oge-1","type":1,"reprompt":0,"folderId":"klasor-1","deletedDate":null,"login":{{"username":"ayse@example.com","password":"bw-Sifresi-7","totp":"otpauth://totp/x?secret={TOTP}"}}}}';;
esac"#
    );
    program(dir, "bw", &body)
}

/// The file that makes the stand-in `bw` read its login as moved out of the folder.
pub fn moved(dir: &Path) -> PathBuf {
    dir.join("moved")
}

/// `pass-cli`: signs in with `PROTON_TOKEN`, keeps the vault `Botlar` with a login for `https://ornek.com`.
pub fn proton_pass(dir: &Path) -> PathBuf {
    let body = format!(
        r#"a="$*"
flag="$PROTON_PASS_SESSION_DIR.in"
case "$a" in
  info) [ -f "$flag" ] && out 'Signed in'; fail 'Not logged in';;
  login) [ "$PROTON_PASS_PERSONAL_ACCESS_TOKEN" = "{PROTON_TOKEN}" ] || fail 'Invalid token'; touch "$flag"; out 'Logged in';;
  "vault list --output json") out '{{"vaults":[{{"name":"Botlar","share_id":"pay1"}}]}}';;
esac
[ -f "$flag" ] || fail 'Session expired'
case "$a" in
  "item list --vault-name Botlar --filter-type login --filter-state active --output json") out '{{"items":[{{"id":"oge1","share_id":"pay1","content":{{"content":{{"Login":{{"username":"ayse","urls":["https://ornek.com"]}}}}}}}},{{"id":"kötü id","share_id":"pay1"}}]}}';;
  "item view pass://pay1/oge1/password") printf 'proton-sifresi\n'; exit 0;;
  "item view pass://pay1/oge1/username") printf 'ayse\n'; exit 0;;
esac"#
    );
    program(dir, "pass-cli", &body)
}
