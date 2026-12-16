use skaera::{App, Window};
use skaera_macros::VisualContext;

#[derive(VisualContext)]
struct MyContext<'a, 'b> {
    #[app]
    app: &'a mut App,
    window: &'b mut Window,
}

fn main() {}
