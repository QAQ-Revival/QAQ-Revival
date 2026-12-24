//! The outgoing rule that keeps a program off the network. Changing rules needs an administrator.

use std::time::Duration;

use windows::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::Registry::{HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegEnumValueW, RegOpenKeyExW},
    },
    core::{PWSTR, w},
};

use super::anticrash::FirewallRule;
use crate::{prelude::*, system::launch::run_hidden};

/// Runs `netsh advfirewall firewall`.
fn netsh(args: &[&str]) -> Result<()> {
    let args: Vec<&str> = ["advfirewall", "firewall"].into_iter().chain(args.iter().copied()).collect();
    let output = run_hidden("netsh.exe", &args, Duration::from_secs(15))?;
    ensure!(output.status.success(), "netsh: {}", output.status);
    Ok(())
}

pub fn block(rule: &FirewallRule) -> Result<()> {
    let program = rule.program.to_string_lossy();
    netsh(&[
        "add",
        "rule",
        &format!("name={}", rule.name),
        "dir=out",
        "action=block",
        &format!("program={program}"),
        "enable=yes",
        "profile=any",
    ])
}

/// Removes a rule. One that is not there is as good: a crash can come between recording a rule
/// and adding it, or between removing it and recording that.
pub fn remove(name: &str) -> Result<()> {
    let removed = netsh(&["delete", "rule", &format!("name={name}")]);
    if removed.is_ok() || !is_present(name)? { Ok(()) } else { removed }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from RegOpenKeyExW and is closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Whether the computer's own rules have one of this name. Reading them needs no administrator.
fn is_present(name: &str) -> Result<bool> {
    let unknown = || Error::msg(t!("backend.games.genshinServices.firewallStateUnknown"));
    let rules = w!(r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules");
    let mut key = HKEY::default();
    // SAFETY: `key` receives the handle.
    let opened = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, rules, None, KEY_READ, &mut key) };
    if opened != ERROR_SUCCESS {
        return Err(unknown());
    }
    let key = Key(key);
    let wanted = format!("|name={}|", name.to_lowercase());
    // The longest value name there is, and more than any rule takes.
    let (mut value, mut data) = (vec![0_u16; 16384], vec![0_u8; 1 << 16]);
    for index in 0.. {
        let (mut value_length, mut length) = (value.len() as u32, data.len() as u32);
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: the lengths are those of the buffers.
        let read = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(value.as_mut_ptr())),
                &mut value_length,
                None,
                Some(&mut kind.0),
                Some(data.as_mut_ptr()),
                Some(&mut length),
            )
        };
        if read == ERROR_NO_MORE_ITEMS {
            break;
        }
        if read != ERROR_SUCCESS {
            return Err(unknown());
        }
        let text: Vec<u16> = data[..length as usize].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        if String::from_utf16_lossy(&text).to_lowercase().contains(&wanted) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_that_does_not_exist_is_absent() {
        assert!(!is_present("Block g0123456789abcdef-000000.exe").unwrap());
    }
}
