use crate::stats::Item;

mod stats {
    pub type Item = i32;

    pub enum Status {
        Ready,
        Full,
    }
}

/// Stores the value displayed by the counter.
pub struct Counter {
    value: Item,
}

pub trait Value {
    fn read(&self) -> Item;
}

impl Value for Counter {
    fn read(&self) -> Item {
        self.value
    }
}

impl Counter {
    pub fn add(&mut self, item: Item) {
        self.value += item;
    }
}

pub fn total(counter: &Counter) -> Item {
    counter.read()
}
