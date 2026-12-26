//! Who plays with what. The rules only ever learn what each player does.

/// Something that one person can play with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    /// With the mouse.
    Keyboard,
    /// The keys for a second person at the same keyboard.
    SecondKeys,
    /// With the [number](lindworm_app::Gamepad::id) that it has while it is plugged in.
    Controller(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Seat {
    Device(Device),
    /// The controller was unplugged.
    Lost,
}

/// The place of each player.
#[derive(Default, Debug)]
pub struct Seats {
    /// From player 1 on, up to the last one who ever sat down. It is empty while only one person
    /// can play.
    all: Vec<Option<Seat>>,
    /// How many can play. Rules may say any number.
    places: usize,
}

impl Seats {
    /// Follows how many can play. Player 1 keeps what was used last, and whoever has no place
    /// any more leaves.
    pub fn set_places(&mut self, places: usize, last: Device) {
        self.places = places;
        if places < 2 {
            self.all.clear();
            return;
        }
        if self.all.is_empty() {
            let first = if last == Device::SecondKeys { Device::Keyboard } else { last };
            self.all.push(Some(Seat::Device(first)));
        }
        self.all.truncate(places);
    }

    /// Somebody pressed something on this. If nobody has it, they get the place of somebody
    /// whose controller is gone, or else the first free one.
    pub fn sit(&mut self, device: Device) {
        if self.player_with(device).is_some() {
            return;
        }
        let lost = self.all.iter().position(|seat| *seat == Some(Seat::Lost));
        let place = lost.or_else(|| self.all.iter().position(Option::is_none));
        if let Some(place) = place {
            self.all[place] = Some(Seat::Device(device));
        } else if !self.all.is_empty() && self.all.len() < self.places {
            self.all.push(Some(Seat::Device(device)));
        }
    }

    pub fn lose(&mut self, device: Device) {
        let lost = self.all.iter_mut().filter(|seat| **seat == Some(Seat::Device(device)));
        lost.for_each(|seat| *seat = Some(Seat::Lost));
    }

    /// `player` counts from 1.
    pub fn send_away(&mut self, player: i32) {
        let place = usize::try_from(player).ok().and_then(|player| player.checked_sub(1));
        if let Some(seat) = place.and_then(|place| self.all.get_mut(place)) {
            *seat = None;
        }
    }

    /// Whether everything belongs to player 1, because nobody else is there.
    pub fn is_alone(&self) -> bool {
        self.all.iter().skip(1).all(Option::is_none)
    }

    /// Everybody who is there, with their numbers.
    pub fn taken(&self) -> impl Iterator<Item = (i32, Seat)> {
        (1..).zip(&self.all).filter_map(|(player, seat)| Some((player, (*seat)?)))
    }

    pub fn player_with(&self, device: Device) -> Option<i32> {
        let mut taken = self.taken();
        taken.find(|(_, seat)| *seat == Seat::Device(device)).map(|(player, _)| player)
    }

    pub fn device_of(&self, player: i32) -> Option<Device> {
        self.taken().find(|(number, _)| *number == player).and_then(|(_, seat)| match seat {
            Seat::Device(device) => Some(device),
            Seat::Lost => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAD: Device = Device::Controller(7);
    const OTHER: Device = Device::Controller(9);

    fn players(seats: &Seats) -> Vec<(i32, Seat)> {
        seats.taken().collect()
    }

    #[test]
    fn whoever_presses_something_gets_the_next_place() {
        let mut seats = Seats::default();
        seats.sit(PAD);
        assert!(seats.is_alone() && players(&seats).is_empty(), "nobody can join");
        seats.set_places(3, PAD);
        assert_eq!(players(&seats), [(1, Seat::Device(PAD))], "player 1 keeps it");
        assert!(seats.is_alone());
        for device in [PAD, OTHER, OTHER, Device::Keyboard, Device::SecondKeys] {
            seats.sit(device);
        }
        assert!(!seats.is_alone());
        let last = (3, Seat::Device(Device::Keyboard));
        assert_eq!(players(&seats), [(1, Seat::Device(PAD)), (2, Seat::Device(OTHER)), last]);
        assert_eq!(seats.player_with(Device::SecondKeys), None, "all places are taken");

        seats.set_places(2, Device::Keyboard);
        assert_eq!(players(&seats).len(), 2, "player 3 has to go");
        seats.set_places(1, OTHER);
        assert!(players(&seats).is_empty(), "everything is for player 1");
    }

    /// Rules can let in as many as they like.
    #[test]
    fn places_that_nobody_has_cost_nothing() {
        let mut seats = Seats::default();
        seats.set_places(usize::MAX, PAD);
        seats.sit(OTHER);
        assert_eq!(seats.player_with(OTHER), Some(2));
        assert!(seats.all.capacity() < 100);
    }

    #[test]
    fn a_controller_that_is_gone_keeps_its_place() {
        let mut seats = Seats::default();
        seats.set_places(4, Device::SecondKeys);
        assert_eq!(seats.device_of(1), Some(Device::Keyboard));
        seats.sit(PAD);
        seats.sit(OTHER);
        seats.lose(PAD);
        assert_eq!(players(&seats)[1], (2, Seat::Lost));
        seats.sit(Device::Controller(10));
        assert_eq!(seats.player_with(Device::Controller(10)), Some(2), "before the free place");

        seats.send_away(2);
        seats.send_away(99);
        seats.send_away(-1);
        assert_eq!(players(&seats).len(), 2);
        seats.sit(PAD);
        assert_eq!(seats.player_with(PAD), Some(2));
    }
}
