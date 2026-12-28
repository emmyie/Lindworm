//! Finding objects by their ids.

use std::collections::HashMap;

use lindworm_world::Scene;

/// Where each object of a scene is in its list, so that finding one takes no walk through
/// all of them. Whatever moves objects around in a list forgets it.
#[derive(Default)]
pub struct Places(Option<(String, HashMap<u32, usize>)>);

impl Places {
    /// Where the object is in the list of the scene with this name.
    pub fn of(&mut self, name: &str, scene: &Scene, id: u32) -> Option<usize> {
        if self.0.as_ref().is_none_or(|(known, _)| known != name) {
            let mut places = HashMap::new();
            for (place, object) in scene.objects.iter().enumerate() {
                places.entry(object.id).or_insert(place);
            }
            self.0 = Some((name.to_owned(), places));
        }
        self.0.as_ref()?.1.get(&id).copied()
    }

    pub fn forget(&mut self) {
        self.0 = None;
    }
}
