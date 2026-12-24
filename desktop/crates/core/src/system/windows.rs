//! This process and the words of command lines.

use std::sync::LazyLock;

use regex::Regex;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// Whether this process runs with an administrator's rights.
pub fn is_process_elevated() -> bool {
    static ELEVATED: LazyLock<bool> = LazyLock::new(|| {
        let mut token = HANDLE::default();
        let mut elevation = TOKEN_ELEVATION::default();
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        let mut returned = 0;
        // SAFETY: the token is closed once, and `elevation` is `size` bytes long and outlives the call.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let read = GetTokenInformation(token, TokenElevation, Some((&raw mut elevation).cast()), size, &mut returned);
            let _ = CloseHandle(token);
            read.is_ok() && elevation.TokenIsElevated != 0
        }
    });
    *ELEVATED
}

/// The words of arguments the user typed. Quotes hold a word together and are taken off.
pub fn parse_launch_args(text: &str) -> Vec<String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*"|'[^']*'|\S+"#).unwrap());
    let quote = ['"', '\''];
    let words = WORD.find_iter(text).map(|word| word.as_str());
    words.map(|word| word.strip_prefix(quote).unwrap_or(word)).map(|word| word.strip_suffix(quote).unwrap_or(word).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_words_stay_together() {
        assert_eq!(parse_launch_args(r#" -a "b c"  'd e' -x="y z" "" "#), ["-a", "b c", "d e", "-x=\"y", "z", ""]);
        assert!(parse_launch_args("  ").is_empty());
    }
}
