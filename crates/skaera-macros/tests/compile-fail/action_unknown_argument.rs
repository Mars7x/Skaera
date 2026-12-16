use skaera_macros::Action;

#[derive(Clone, PartialEq, Action)]
#[action(namespace = editor, no_serialize)]
struct Undo;

fn main() {}
