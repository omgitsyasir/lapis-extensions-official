//! Where the local Discord client listens: `discord-ipc-0` to `discord-ipc-9`, as a named
//! pipe on Windows and a Unix socket under the runtime and temp folders elsewhere (also the
//! Snap and Flatpak locations).

use tokio::io::{AsyncRead, AsyncWrite};

use crate::error::DiscordError;
use crate::Result;

/// How many numbered endpoints Discord may use.
pub const ENDPOINT_COUNT: u32 = 10;

/// The environment variables naming Unix base folders, in the order tried; `/tmp` comes last.
pub const UNIX_BASE_VARS: [&str; 4] = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"];

/// The last-resort Unix base folder.
pub const UNIX_FALLBACK_BASE: &str = "/tmp";

/// The per-user runtime folders, `/run/user/<uid>`: the first base when `XDG_RUNTIME_DIR` is
/// unset or empty (core starts sidecars with a cleared environment).
pub const RUN_USER_BASE: &str = "/run/user";

/// Where the process's uid is read on Linux.
const PROC_STATUS: &str = "/proc/self/status";

/// Sub-folders of each base: the plain folder, then Snap and Flatpak (Discord and Vesktop).
pub const UNIX_SUBDIRS: [&str; 5] = [
    "",
    "app/com.discordapp.Discord",
    "snap.discord",
    ".flatpak/com.discordapp.Discord/xdg-run",
    ".flatpak/dev.vencord.Vesktop/xdg-run",
];

/// A bidirectional byte stream to Discord.
pub trait IpcStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IpcStream for T {}

/// The stream type [`connect`] returns.
pub type BoxedStream = Box<dyn IpcStream>;

/// The Windows pipe names, in order.
pub fn windows_candidates() -> Vec<String> {
    (0..ENDPOINT_COUNT)
        .map(|i| format!(r"\\.\pipe\discord-ipc-{i}"))
        .collect()
}

/// The real uid from the text of `/proc/self/status`: the first number of the `Uid:` line.
pub fn uid_from_proc_status(text: &str) -> Option<u32> {
    text.lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|uid| uid.parse().ok())
}

/// The Unix socket paths, in order: for each base (set variables, then `/tmp`, without
/// duplicates), for each sub-folder, `discord-ipc-0` to `discord-ipc-9`. `env` reads one
/// variable; tests inject a map. Same as [`unix_candidates_for`] without a uid.
pub fn unix_candidates(env: impl Fn(&str) -> Option<String>) -> Vec<String> {
    unix_candidates_for(env, None)
}

/// [`unix_candidates`], with `/run/user/<uid>` as the first base when `XDG_RUNTIME_DIR` is
/// unset or empty and the uid is known.
pub fn unix_candidates_for(env: impl Fn(&str) -> Option<String>, uid: Option<u32>) -> Vec<String> {
    let mut bases: Vec<String> = Vec::new();
    let xdg_missing = env("XDG_RUNTIME_DIR").is_none_or(|v| v.is_empty());
    let run_user = uid
        .filter(|_| xdg_missing)
        .map(|uid| format!("{RUN_USER_BASE}/{uid}"));
    let from_env = UNIX_BASE_VARS.iter().filter_map(|key| env(key));
    let all = run_user
        .into_iter()
        .chain(from_env)
        .chain(std::iter::once(UNIX_FALLBACK_BASE.to_owned()));
    for base in all {
        let trimmed = base.trim_end_matches('/');
        let base = if trimmed.is_empty() && !base.is_empty() {
            "/".to_owned()
        } else {
            trimmed.to_owned()
        };
        if !base.is_empty() && !bases.contains(&base) {
            bases.push(base);
        }
    }
    let mut out = Vec::new();
    for base in &bases {
        for sub in UNIX_SUBDIRS {
            let dir = match (base.as_str(), sub) {
                (b, "") => b.to_owned(),
                ("/", s) => format!("/{s}"),
                (b, s) => format!("{b}/{s}"),
            };
            for i in 0..ENDPOINT_COUNT {
                let sep = if dir.ends_with('/') { "" } else { "/" };
                out.push(format!("{dir}{sep}discord-ipc-{i}"));
            }
        }
    }
    out
}

/// The Unix candidates for this process's environment and uid (`/proc/self/status`; not
/// readable means no `/run/user` base).
pub fn unix_candidates_from_env() -> Vec<String> {
    let uid = std::fs::read_to_string(PROC_STATUS)
        .ok()
        .and_then(|text| uid_from_proc_status(&text));
    unix_candidates_for(
        |key| {
            std::env::var_os(key)
                .and_then(|v| v.into_string().ok())
                .filter(|v| !v.is_empty())
        },
        uid,
    )
}

/// Returns whether a local Discord IPC endpoint is present (does not connect or handshake).
pub fn detect_local_discord() -> bool {
    #[cfg(windows)]
    {
        const ERROR_PIPE_BUSY: i32 = 231;
        for name in windows_candidates() {
            match std::fs::metadata(&name) {
                Ok(_) => return true,
                Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY) => return true,
                Err(_) => {}
            }
        }
        false
    }
    #[cfg(unix)]
    {
        unix_candidates_from_env()
            .iter()
            .any(|p| std::path::Path::new(p).exists())
    }
    #[cfg(not(any(windows, unix)))]
    {
        false
    }
}

/// Connects to the first endpoint that answers.
pub async fn connect() -> Result<BoxedStream> {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        for name in windows_candidates() {
            if let Ok(pipe) = ClientOptions::new().open(&name) {
                return Ok(Box::new(pipe));
            }
        }
    }
    #[cfg(unix)]
    {
        for path in unix_candidates_from_env() {
            if let Ok(socket) = tokio::net::UnixStream::connect(&path).await {
                return Ok(Box::new(socket));
            }
        }
    }
    Err(DiscordError::not_running(
        "no Discord IPC endpoint answered; is Discord running?",
    ))
}
