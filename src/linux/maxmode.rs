// Max mode is a matter of Windows (../maxmode.rs): what starts with it is switched off for one restart. On Linux there is none; what asks for it gets
// that answer, and the pages leave it out (`HERE`).
use crate::util::Config;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

pub const HERE: bool = false;
pub const BACK: &str = "Back to normal";
const NONE: &str = "Max mode is for Windows only.";
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    All,
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Start {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub stays: String,
    pub locked: bool,
    pub exe: String,
}
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub was: Vec<String>,
    pub before: (u64, u64),
    pub after: Option<(u64, u64)>,
}
pub struct Place;
impl Place {
    pub fn new(_: &Config) -> Place {
        Place
    }
    pub fn record(&self) -> Option<Record> {
        None
    }
    pub fn started_since(&self, _: &Record) -> bool {
        false
    }
    pub fn look(&self) -> (Vec<Start>, Vec<String>, bool) {
        (vec![], vec![], false)
    }
}
impl crate::core::Shared {
    pub fn max_view(&self) -> Value {
        json!({"on": false, "starts": [], "open": [], "real": false, "busy": 0, "screens": 1, "stops": [], "keeps": {}})
    }
    pub fn max_on(&self) -> bool {
        false
    }
    pub fn max_enter(&self, _: &[String], _: &[String], _: bool, _: bool) -> Result<Value, String> {
        Err(NONE.into())
    }
    pub fn max_restart(&self) -> Result<Value, String> {
        Err(NONE.into())
    }
    pub fn max_leave(&self, _: bool) -> Result<Value, String> {
        Err(NONE.into())
    }
}
pub fn normal(_: &Path) -> Result<bool, String> {
    Ok(false)
}
pub fn start_again(_: &str) {}
pub fn settle_later(_: &Config, _: impl FnOnce() + Send + 'static) {}
