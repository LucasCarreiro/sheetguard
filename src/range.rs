#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range<T> {
    pub min: T,
    pub max: T,
}

impl<T: Copy + Ord> Range<T> {
    pub fn widen(range: &mut Option<Self>, value: T) {
        Self::merge(
            range,
            Some(Self {
                min: value,
                max: value,
            }),
        );
    }

    pub fn merge(range: &mut Option<Self>, other: Option<Self>) {
        *range = match (*range, other) {
            (Some(left), Some(right)) => Some(Self {
                min: left.min.min(right.min),
                max: left.max.max(right.max),
            }),
            (left, right) => left.or(right),
        };
    }
}
