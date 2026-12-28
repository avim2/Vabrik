// Does Windows' firewall stop phones and other PCs from reaching this program? Windows asks once about every program that listens,
// and until somebody presses Allow it keeps a rule that blocks it. A program with a new name or in a new folder is asked about anew,
// so a phone that worked yesterday finds nobody. Vabrik only reads the rules and says so; it never changes the firewall (SECURITY.md).
use std::path::Path;
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const RULES: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";

/// a rule that is on and blocks what comes in to `exe` ("v2.33|Action=Block|Active=TRUE|Dir=In|...|App=C:\x.exe|...")
fn blocks(rule: &str, exe: &str) -> bool {
    let has = |k: &str, v: &str| rule.split('|').filter_map(|f| f.split_once('=')).any(|(a, b)| a.eq_ignore_ascii_case(k) && b.eq_ignore_ascii_case(v));
    has("Action", "Block") && has("Active", "TRUE") && has("Dir", "In") && has("App", exe)
}
pub fn stopped() -> bool {
    std::env::current_exe().is_ok_and(|e| stopped_of(&e))
}
fn stopped_of(exe: &Path) -> bool {
    let exe = exe.to_string_lossy();
    crate::maxmode::values(HKEY_LOCAL_MACHINE, RULES).iter().any(|(_, _, b)| blocks(&crate::maxmode::text(b), &exe))
}
/// Windows' own list of programs that are let through, for the owner to tick this one
pub fn open_list() -> Result<(), String> {
    crate::projects::shell_run("control.exe", "/name Microsoft.WindowsFirewall /page pageConfigureApps")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_that_blocks_this_program_is_seen() {
        let exe = r"D:\Vabrik\desk\vabrik.exe";
        let rule = |a: &str, on: &str, dir: &str, app: &str| format!("v2.33|Action={}|Active={}|Dir={}|Protocol=6|Profile=Public|App={}|Name=vabrik|Desc=vabrik|Defer=User|", a, on, dir, app);
        assert!(blocks(&rule("Block", "TRUE", "In", exe), exe) && blocks(&rule("Block", "TRUE", "In", r"d:\VABRIK\desk\Vabrik.exe"), exe));
        for r in [rule("Allow", "TRUE", "In", exe), rule("Block", "FALSE", "In", exe), rule("Block", "TRUE", "Out", exe), rule("Block", "TRUE", "In", r"D:\Vabrik\desk\open-desk.exe"), String::new()] {
            assert!(!blocks(&r, exe), "{}", r);
        }
        assert!(!crate::maxmode::values(HKEY_LOCAL_MACHINE, RULES).is_empty(), "the rules can be read without being an administrator");
        assert!(!stopped_of(Path::new(r"C:\no such folder\nobody.exe")));
    }
}
