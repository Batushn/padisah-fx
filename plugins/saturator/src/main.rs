use nih_plug::prelude::*;
use padisah_saturator::Saturator;

fn main() {
    nih_export_standalone::<Saturator>();
}
