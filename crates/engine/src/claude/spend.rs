//! A Claude account's own spending limits, in words for a chat. The CLI ends its sentence with a command of its terminal
//! ("run /usage-credits to ask your admin for a higher limit"); sent in a chat, that is only a message to the bot.

const COMMAND: &str = "/usage-credits";

/// `reason` with what it says of the command put as what the person can do.
pub(super) fn plain(reason: String) -> String {
    if !reason.contains(COMMAND) {
        return reason;
    }
    let kept: Vec<&str> = reason
        .split(" · ")
        .flat_map(|part| part.split(". "))
        .filter(|s| !s.contains(COMMAND))
        .map(|s| s.trim().trim_end_matches('.'))
        .filter(|s| !s.is_empty())
        .collect();
    let said = if kept.is_empty() { "The Claude account reached a spending limit".to_owned() } else { kept.join(". ") };
    let raised = if reason.to_lowercase().contains("admin") {
        "The admin of its Claude organization can allow more"
    } else {
        "More can be allowed in the usage settings on claude.ai"
    };
    format!("{said}. {raised}; until then, the bot can go on with another account or model.")
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn a_spending_limit_names_no_command_of_the_terminal() {
        let say = |s: &str| plain(s.to_owned());
        assert_eq!(
            say("You've hit your individual spend limit · run /usage-credits to ask your admin for a higher limit"),
            "You've hit your individual spend limit. The admin of its Claude organization can allow more; until then, the bot can go on with another account or model."
        );
        let own = say("You're out of usage credits. Run /usage-credits to keep using Opus");
        assert!(own.starts_with("You're out of usage credits. More can be allowed in the usage settings on claude.ai;"), "{own}");
        assert!(!say("/usage-credits to adjust your monthly spend limit").contains('/'));
        assert_eq!(say("Credit balance is too low"), "Credit balance is too low");
    }
}
