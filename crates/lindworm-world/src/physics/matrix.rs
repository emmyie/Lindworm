//! A 2 by 2 matrix of [`Fine`] numbers, for what depends on the direction, such as how far a
//! push moves a point.

use core::ops::{Add, Mul, Sub};

use super::fine::{Fine, Fine2};

/// The rows of it.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Matrix {
    pub x: Fine2,
    pub y: Fine2,
}

impl Matrix {
    pub const ZERO: Matrix = Matrix { x: Fine2::ZERO, y: Fine2::ZERO };

    /// The same in every direction.
    pub const fn even(value: Fine) -> Matrix {
        Matrix { x: Fine2::new(value, Fine::ZERO), y: Fine2::new(Fine::ZERO, value) }
    }

    /// The column `down` times the row `across`.
    pub fn outer(down: Fine2, across: Fine2) -> Matrix {
        Matrix { x: across * down.x, y: across * down.y }
    }

    pub fn times(self, factor: Fine) -> Matrix {
        Matrix { x: self.x * factor, y: self.y * factor }
    }

    pub fn of(self, vector: Fine2) -> Fine2 {
        Fine2::new(self.x.dot(vector), self.y.dot(vector))
    }

    /// Zero if there is none.
    pub fn inverse(self) -> Matrix {
        let det = self.x.x * self.y.y - self.x.y * self.y.x;
        if det == Fine::ZERO {
            return Matrix::ZERO;
        }
        let each = |value: Fine| value.over(det);
        Matrix {
            x: Fine2::new(each(self.y.y), each(-self.x.y)),
            y: Fine2::new(each(-self.y.x), each(self.x.x)),
        }
    }

    fn column(self, is_x: bool) -> Fine2 {
        if is_x { Fine2::new(self.x.x, self.y.x) } else { Fine2::new(self.x.y, self.y.y) }
    }
}

impl Add for Matrix {
    type Output = Matrix;
    fn add(self, other: Matrix) -> Matrix {
        Matrix { x: self.x + other.x, y: self.y + other.y }
    }
}

impl Sub for Matrix {
    type Output = Matrix;
    fn sub(self, other: Matrix) -> Matrix {
        Matrix { x: self.x - other.x, y: self.y - other.y }
    }
}

impl Mul for Matrix {
    type Output = Matrix;
    fn mul(self, other: Matrix) -> Matrix {
        let (first, second) = (other.column(true), other.column(false));
        Matrix {
            x: Fine2::new(self.x.dot(first), self.x.dot(second)),
            y: Fine2::new(self.y.dot(first), self.y.dot(second)),
        }
    }
}
