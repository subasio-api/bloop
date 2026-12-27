//! Level 0: what of this computer's screen is private. It is asked when windows
//! are listed, when one is chosen, and again for every picture before it leaves,
//! because the same window can turn to something else.
use crate::Window;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Judged {
    Open,
    /// Private until the person at this computer says otherwise for this one
    /// window and this once: a browser shows everything of somebody's life.
    AskFirst,
    /// Never shown, whoever asks: passwords, keys, and Bloop itself.
    Never,
}

/// Programs that hold passwords or keys, by a part of what the system or people
/// call them, in small letters without spaces.
const SECRETS: &[&str] = &[
    "1password",
    "bitwarden",
    "vaultwarden",
    "keepass",
    "lastpass",
    "dashlane",
    "keeper",
    "nordpass",
    "protonpass",
    "proton.pass",
    "enpass",
    "roboform",
    "strongbox",
    "buttercup",
    "passbolt",
    "authy",
    "yubico",
    "secrets.app",
    "com.apple.passwords",
    "keychainaccess",
    "securityagent",
    "localauthentication",
    "coreauthui",
    "credentialuibroker",
    "consent.exe",
    "lockapp",
    "logonui",
    "loginwindow",
    "gpg",
    "kleopatra",
    "ledgerlive",
    "app.bloop",
    "bloop-desktop",
];
const BROWSERS: &[&str] = &[
    "com.apple.safari",
    "com.google.chrome",
    "chrome.exe",
    "chromium",
    "org.mozilla",
    "firefox",
    "com.microsoft.edgemac",
    "msedge",
    "com.brave",
    "brave.exe",
    "com.operasoftware",
    "opera.exe",
    "com.vivaldi",
    "vivaldi",
    "company.thebrowser",
    "arc.exe",
    "duckduckgo",
    "org.torproject",
    "tor browser",
    "torbrowser",
    "zen-browser",
    "zen.exe",
    "librewolf",
    "waterfox",
    "kagi",
    "iexplore",
    "com.openai.atlas",
    "ai.perplexity.comet",
];

fn small(text: &str) -> String {
    (text.chars().filter(|c| !c.is_whitespace()))
        .flat_map(char::to_lowercase)
        .collect()
}
/// Whether the title names a file that usually holds secrets.
fn secret_file(title: &str) -> bool {
    let title = title.to_lowercase();
    // An editor writes the name beside other words, a path or its own signs.
    let words =
        title.split(|c: char| c.is_whitespace() || "/\\:|\"'`()[]{}<>,;*•●—–“”‘’".contains(c));
    words.into_iter().any(|word| {
        let word = word.trim_end_matches(['.', '…']);
        let ends = |all: &[&str]| all.iter().any(|end| word.ends_with(end));
        word.starts_with(".env")
            || word == "env"
            || ends(&[
                ".env",
                ".pem",
                ".key",
                ".p12",
                ".pfx",
                ".kdbx",
                ".ppk",
                ".keystore",
            ])
            || word.contains(".env.")
            || word.starts_with("id_rsa")
            || word.starts_with("id_ed25519")
            || word.starts_with("id_ecdsa")
            || [".netrc", ".npmrc", ".pypirc", ".pgpass", ".htpasswd"].contains(&word)
            || (word.starts_with("credentials") || word.starts_with("secrets"))
                && (word.contains('.') || word.len() <= "credentials".len())
    })
}
pub fn judge(w: &Window) -> Judged {
    let (program, app) = (small(&w.program), small(&w.app));
    let one_of = |names: &[&str]| {
        (names.iter().map(|n| small(n))).any(|n| program.contains(&n) || app.contains(&n))
    };
    // A program nobody can name could be any of them.
    if (program.is_empty() && app.is_empty()) || one_of(SECRETS) || secret_file(&w.title) {
        return Judged::Never;
    }
    // Without a title nobody can say that it shows no such file.
    if one_of(BROWSERS) || w.title.trim().is_empty() {
        return Judged::AskFirst;
    }
    Judged::Open
}
/// Whether a picture of it may leave now. `asked`: the person at this computer
/// chose this window although it is private by default.
pub fn may_show(w: &Window, asked: bool) -> bool {
    match judge(w) {
        Judged::Open => true,
        Judged::AskFirst => asked,
        Judged::Never => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(app: &str, program: &str, title: &str) -> Window {
        Window {
            id: 1,
            app: app.into(),
            program: program.into(),
            title: title.into(),
            place: [0, 0, 100, 100],
            pid: 1,
        }
    }

    #[test]
    fn passwords_keys_and_bloop_itself_are_never_shown() {
        for (app, program) in [
            ("1Password", "com.1password.1password"),
            ("Bitwarden", "com.bitwarden.desktop"),
            ("KeePassXC", "org.keepassxc.keepassxc"),
            ("KeePass", "KeePass.exe"),
            ("Passwords", "com.apple.Passwords"),
            ("Keychain Access", "com.apple.keychainaccess"),
            ("Proton Pass", "ProtonPass.exe"),
            ("Bloop", "app.bloop.transfer"),
            ("Bloop RC", "app.bloop.transfer.rc"),
            ("", ""),
        ] {
            let w = window(app, program, "Anything");
            assert_eq!(judge(&w), Judged::Never, "{app}");
            assert!(!may_show(&w, true), "{app}: not even when asked");
        }
    }
    #[test]
    fn an_editor_is_private_while_it_shows_secrets() {
        for title in [
            ".env",
            ".env — site",
            "site/.env.local - Visual Studio Code",
            "● .env.production — api",
            "prod.env",
            "~/work/.envrc",
            "\"C:\\work\\.env\" - Notepad",
            "*.env - Notepad++",
            "id_ed25519 (~/.ssh) - VIM",
            "server.pem",
            "credentials.json — api",
            "secrets.yaml",
            ".npmrc",
        ] {
            let w = window("Code", "com.microsoft.VSCode", title);
            assert!(!may_show(&w, true), "{title}");
        }
        for title in [
            "main.rs — bloop",
            "environment.ts",
            "Environment",
            "keys.ts",
            "envelope.md",
        ] {
            let w = window("Code", "com.microsoft.VSCode", title);
            assert_eq!(judge(&w), Judged::Open, "{title}");
        }
    }
    #[test]
    fn a_browser_needs_a_yes_and_so_does_a_window_without_a_title() {
        for (app, program) in [
            ("Safari", "com.apple.Safari"),
            ("Google Chrome", "com.google.Chrome"),
            // An app that is a page in a browser.
            ("Mail", "com.google.Chrome.app.fmgjjmmm"),
            ("Firefox", "firefox.exe"),
            ("Arc", "company.thebrowser.Browser"),
            ("Microsoft Edge", "msedge.exe"),
        ] {
            let w = window(app, program, "News");
            assert_eq!(judge(&w), Judged::AskFirst, "{app}");
            assert!(!may_show(&w, false) && may_show(&w, true), "{app}");
        }
        let nameless = window("Code", "com.microsoft.VSCode", " ");
        assert_eq!(judge(&nameless), Judged::AskFirst);
    }
}
