//! fn fake() {}
#![allow(dead_code)]
use std::fmt;
/* outer /* fn fake2() {} */ still a comment */
pub(crate) const LIMIT: usize = 10; // @@ const LIMIT +0
static mut COUNT: [u8; 3] = [0; 3]; // @@ static COUNT +0
pub type Pair<T> = (T, T); // @@ type Pair +0
#[derive(Debug, Clone)]
pub struct Point<const N: usize, 'a, T: Fn(u8) -> u8 = fn(u8) -> u8> { x: &'a [T; N] } // @@ struct Point +0
struct Unit; // @@ struct Unit +0
struct Tuple(pub u8, String); // @@ struct Tuple +0
pub enum Shape { Round { r: f32 }, Flat(u8) } // @@ enum Shape +0
union Bits { a: u32, b: f32 } // @@ union Bits +0
pub trait Draw: fmt::Debug { // @@ trait Draw +4
    const SIDES: u8; // @@ const SIDES +0
    type Out; // @@ type Out +0
    fn draw(&self) -> Self::Out where Self: Sized; // @@ fn draw +0
}
impl<'a, T, const N: usize> fmt::Display for Point<N, 'a, T> where T: Fn(u8) -> u8 { // @@ impl Point +4
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { // @@ fn fmt +2
        write!(f, "}} fn fake3() {{ {}", '{')
    }
}
impl Unit { // @@ impl Unit +7
    pub const fn new() -> Self { Unit } // @@ fn new +0
    pub(in crate::a) async unsafe fn go<F: FnOnce() -> bool>(f: F) -> impl Iterator<Item = u8> { // @@ fn go +4
        fn nested() {} // @@ fn nested +0
        let text = r#"fn fake4() { " "#;
        let c = b'"'; let d = '\''; let life: &'static str = "";
    }
}
extern "C" { fn from_c(a: i32) -> i32; } // @@ fn from_c +0
pub extern "system" fn callback(_: *const u8) {} // @@ fn callback +0
mod inner { // @@ mod inner +2
    pub fn deep() -> [u8; { 1 + 2 }] { [0; 3] } // @@ fn deep +0
}
mod other; // @@ mod other +0
macro_rules! make { ($n:ident) => { fn $n() {} fn fake5() {} }; } // @@ macro make +0
fn r#type(r#fn: u8) -> u8 { r#fn } // @@ fn type +0
#[cfg(test)]
mod tests { #[test] fn works() { assert!(true) } } // @@ mod tests +0 | fn works +0
