use nih_plug::prelude::*;
use padisah_compressor::Compressor;

fn main() {
    nih_export_standalone::<Compressor>();
}
