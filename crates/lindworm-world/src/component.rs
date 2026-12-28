use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;

use lindworm_sim::{EntityId, StateHash, StateHasher, Table};

use crate::{Field, Objects};

/// Values that can be given to an object. Derive it with
/// `#[derive(Component)]`.
///
/// Tools read and write the fields by name, as text.
pub trait Component: Clone + Default + StateHash + Send + Sync + 'static {
    /// The comment on the struct.
    const DOC: &'static str;
    const FIELDS: &'static [Field];

    fn read(&self, field: &str, objects: &Objects) -> Option<String>;

    /// # Errors
    ///
    /// If there is no such field, or if the text does not fit it.
    fn write(&mut self, field: &str, text: &str, objects: &Objects) -> Result<(), String>;
}

/// The [`Table`] of any component, for code that treats all of them alike.
pub trait AnyTable {
    fn doc(&self) -> &'static str;
    fn fields(&self) -> &'static [Field];
    fn has(&self, id: EntityId) -> bool;
    /// See [`Table::bytes`].
    fn bytes(&self) -> u64;
    /// Whether no object has this component.
    fn is_empty(&self) -> bool;
    /// See [`Table::hide`].
    fn hide(&mut self, places: Option<Arc<Vec<u64>>>);
    /// See [`Table::filled`].
    fn filled(&self) -> &[u64];
    /// Gives the object a component with default values, if it has none yet.
    fn add(&mut self, id: EntityId);
    fn read(&self, id: EntityId, field: &str, objects: &Objects) -> Option<String>;

    /// # Errors
    ///
    /// If the object has no such component, or as for [`Component::write`].
    fn write(
        &mut self,
        id: EntityId,
        field: &str,
        text: &str,
        objects: &Objects,
    ) -> Result<(), String>;

    /// Sums up all values, to compare them with those of another tick or run.
    fn hash(&self) -> u64;

    /// Drops the values of objects that are gone.
    fn clean_up(&mut self, objects: &Objects);

    /// Takes the values of these objects out, to be kept while they are away. Returns them
    /// with their hash, or nothing if none of them had the component.
    fn take(&mut self, ids: &[EntityId]) -> Option<(Arc<dyn Any + Send + Sync>, u64)>;

    /// Gives back what [`AnyTable::take`] took, to those for which `is_there` is true.
    fn put(&mut self, values: &dyn Any, is_there: &dyn Fn(EntityId) -> bool);
}

impl<T: Component> AnyTable for Table<T> {
    fn doc(&self) -> &'static str {
        T::DOC
    }

    fn fields(&self) -> &'static [Field] {
        T::FIELDS
    }

    fn has(&self, id: EntityId) -> bool {
        Table::has(self, id)
    }

    fn bytes(&self) -> u64 {
        Table::bytes(self)
    }

    fn is_empty(&self) -> bool {
        self.iter_all().next().is_none()
    }

    fn hide(&mut self, places: Option<Arc<Vec<u64>>>) {
        Table::hide(self, places);
    }

    fn filled(&self) -> &[u64] {
        Table::filled(self)
    }

    fn add(&mut self, id: EntityId) {
        if !Table::has(self, id) {
            self.set(id, T::default());
        }
    }

    fn read(&self, id: EntityId, field: &str, objects: &Objects) -> Option<String> {
        self.get(id)?.read(field, objects)
    }

    fn write(
        &mut self,
        id: EntityId,
        field: &str,
        text: &str,
        objects: &Objects,
    ) -> Result<(), String> {
        let component = self.get_mut(id).ok_or("the object does not have this component")?;
        component.write(field, text, objects)
    }

    fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.hash_into(&mut hasher);
        hasher.finish()
    }

    fn clean_up(&mut self, objects: &Objects) {
        self.retain(|id| objects.get(id).is_some());
    }

    fn take(&mut self, ids: &[EntityId]) -> Option<(Arc<dyn Any + Send + Sync>, u64)> {
        let values = ids.iter().filter_map(|id| Some((*id, self.remove(*id)?)));
        let values: Vec<(EntityId, T)> = values.collect();
        if values.is_empty() {
            return None;
        }
        let mut hasher = StateHasher::new();
        for (id, value) in &values {
            id.hash_into(&mut hasher);
            value.hash_into(&mut hasher);
        }
        Some((Arc::new(values), hasher.finish()))
    }

    fn put(&mut self, values: &dyn Any, is_there: &dyn Fn(EntityId) -> bool) {
        let Some(values) = values.downcast_ref::<Vec<(EntityId, T)>>() else { return };
        for (id, value) in values.iter().filter(|(id, _)| is_there(*id)) {
            self.set(*id, value.clone());
        }
    }
}
