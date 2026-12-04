use crate::Result;

/// Moves other apps' output (or input) to one device and puts each back (`approute.AppRouter`). Every change is
/// backed up before it is made, so `recover` can undo what a crashed run left.
pub trait AppRouter: Send {
    fn supported(&self) -> bool;
    /// Sends every app playing now, and the running apps of `also`, to the device; returns the exes sent this time.
    fn route(&mut self, device: &str, also: &[&str]) -> Result<Vec<String>>;
    /// Puts back every app sent that runs now; returns those exes. One not running is put back when it runs again.
    fn restore(&mut self) -> Result<Vec<String>>;
    /// Some app is still sent (or waits to be put back).
    fn pending(&self) -> bool;
    fn recover(&mut self) -> Result<()>;
}
