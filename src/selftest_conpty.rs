// A console of the system's own without a window, for the terminal's program: real keys go in, what it draws comes out, and is put together
// to the screen a person would see. The console itself is in os/win_try.rs and os/linux_try.rs.

/// as much of a terminal as Windows' console asks of one
pub(crate) struct Screen {
    w: usize,
    h: usize,
    at: (usize, usize),
    cells: Vec<char>,
    rest: Vec<u8>,
}
impl Screen {
    pub(crate) fn new(w: usize, h: usize) -> Screen {
        Screen { w, h, at: (0, 0), cells: vec![' '; w * h], rest: vec![] }
    }
    fn clear(&mut self, from: usize, to: usize) {
        let n = self.cells.len();
        self.cells[from.min(n)..to.min(n)].fill(' ');
    }
    /// gives what the terminal has to answer
    pub(crate) fn hear(&mut self, b: &[u8]) -> String {
        self.rest.extend_from_slice(b);
        // (a letter of several bytes may come in two parts)
        let ok = match std::str::from_utf8(&self.rest) {
            Ok(t) => t.len(),
            Err(e) => e.valid_up_to(),
        };
        let all: Vec<char> = String::from_utf8_lossy(&self.rest[..ok]).chars().collect();
        let (mut i, mut say) = (0, String::new());
        while i < all.len() {
            let c = all[i];
            if c == '\x1b' {
                let Some(k) = all.get(i + 1) else { break };
                if *k == '[' {
                    let Some(n) = all[i + 2..].iter().position(|c| ('@'..='~').contains(c)) else { break };
                    let args: String = all[i + 2..i + 2 + n].iter().collect();
                    let v: Vec<usize> = args.split(';').map(|x| x.parse().unwrap_or(0)).collect();
                    let one = v[0].max(1);
                    let here = self.at.1 * self.w + self.at.0;
                    let row = self.at.1 * self.w;
                    match all[i + 2 + n] {
                        'H' => self.at = (v.get(1).copied().unwrap_or(1).max(1) - 1, one - 1),
                        'A' => self.at.1 = self.at.1.saturating_sub(one),
                        'B' => self.at.1 += one,
                        'C' => self.at.0 += one,
                        'D' => self.at.0 = self.at.0.saturating_sub(one),
                        'G' => self.at.0 = one - 1,
                        'K' => self.clear(here, row + self.w),
                        'X' => self.clear(here, here + one),
                        'J' if v[0] == 2 => self.clear(0, usize::MAX),
                        'J' => self.clear(here, usize::MAX),
                        'n' if v[0] == 6 => say.push_str("\x1b[1;1R"),
                        'c' if args.is_empty() => say.push_str("\x1b[?61;4c"),
                        _ => {}
                    }
                    self.at = (self.at.0.min(self.w - 1), self.at.1.min(self.h - 1));
                    i += n + 3;
                } else if *k == ']' {
                    let Some(n) = all[i..].iter().position(|c| *c == '\x07' || *c == '\\') else { break };
                    i += n + 1;
                } else {
                    i += 2;
                }
                continue;
            }
            match c {
                '\r' => self.at.0 = 0,
                '\n' => self.at.1 = (self.at.1 + 1).min(self.h - 1),
                '\x08' => self.at.0 = self.at.0.saturating_sub(1),
                c if c.is_control() => {}
                c => {
                    if self.at.0 >= self.w {
                        self.at = (0, (self.at.1 + 1).min(self.h - 1));
                    }
                    let n = self.at.1 * self.w + self.at.0;
                    self.cells[n] = c;
                    self.at.0 += 1;
                }
            }
            i += 1;
        }
        let left: String = all[i..].iter().collect();
        self.rest = left.into_bytes().into_iter().chain(self.rest[ok..].to_vec()).collect();
        say
    }
    pub(crate) fn text(&self) -> String {
        self.cells.chunks(self.w).map(|r| r.iter().collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }
}

pub(crate) use crate::os::Console;
