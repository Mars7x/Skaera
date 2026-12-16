use skaera_macros::Refineable;

#[derive(Clone, Refineable)]
struct Style {
    #[refineable]
    corners: [f32; 4],
}

fn main() {}
