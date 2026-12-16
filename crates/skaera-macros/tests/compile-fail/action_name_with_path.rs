use skaera_macros::Action;

#[derive(Clone, PartialEq, Action)]
#[action(name = "editor::Undo")]
struct Undo;

fn main() {}
