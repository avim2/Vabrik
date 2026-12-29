// Does this PC's firewall stop phones and other PCs from reaching this program? Linux has no rules for single programs, and what stands in a
// firewall can only be read by the administrator, so nothing is claimed here (../letin.rs reads Windows' rules).
pub fn stopped() -> bool {
    false
}
pub fn open_list() -> Result<(), String> {
    Err("If a firewall runs on this PC, let Vabrik's port through there. For Ubuntu's own that is: sudo ufw allow <port>/tcp".into())
}
