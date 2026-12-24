/// Reads numbers of any number of bits. The lowest bit comes first.
pub struct Bits<'a> {
    data: &'a [u8],
    place: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Bits<'a> {
        Bits { data, place: 0 }
    }

    /// Nothing at the end of the packet. Encoders may leave out what is zero there, so
    /// this is no mistake.
    pub fn bit(&mut self) -> Option<bool> {
        let byte = self.data.get(self.place / 8)?;
        let bit = byte >> (self.place % 8) & 1;
        self.place += 1;
        Some(bit == 1)
    }

    /// A number of up to 32 bits.
    pub fn number(&mut self, bits: u32) -> Option<u32> {
        let mut number = 0;
        for place in 0..bits {
            number |= u32::from(self.bit()?) << place;
        }
        Some(number)
    }

    /// The same for places in lists and lengths.
    pub fn count(&mut self, bits: u32) -> Option<usize> {
        self.number(bits).map(|number| number as usize)
    }
}

/// How many bits it takes to write a number.
pub fn width(number: usize) -> u32 {
    usize::BITS - number.leading_zeros()
}
