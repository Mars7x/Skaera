use skaera::App;
use skaera_macros::AppContext;

#[derive(AppContext)]
struct MyContext<'a> {
    app: &'a mut App,
}

fn main() {}
