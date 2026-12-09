/// What `Element`'s methods are handed as `inspector_id`: always `None`, as
/// Skaero has no inspector (gpui's, which identified elements by where they
/// were made, is gone). The parameter stays so the elements Skiff and Aera
/// implement keep their signatures; it can go with them.
#[derive(Debug, Eq, PartialEq, Hash, Clone)]
pub struct InspectorElementId {}
