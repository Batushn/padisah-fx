//! The choices the synth offers, each with its name on screen and the name
//! Serum 2 stores for it, so presets can be read without a second table.

macro_rules! choices {
    ($(#[$m:meta])* $name:ident { $($var:ident = $show:literal, $serum:literal;)* }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum $name { $($var,)* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$var,)*];
            /// Names on screen, in order.
            pub const NAMES: &'static [&'static str] = &[$($show,)*];
            const SERUM: &'static [&'static str] = &[$($serum,)*];

            /// The choice at a parameter value, clamped into the list.
            #[inline]
            pub fn at(v: f32) -> Self {
                let i = (v + 0.5).max(0.0) as usize;
                Self::ALL[i.min(Self::ALL.len() - 1)]
            }

            pub fn index(self) -> usize {
                self as usize
            }

            pub fn show(self) -> &'static str {
                Self::NAMES[self as usize]
            }

            pub fn serum(self) -> &'static str {
                Self::SERUM[self as usize]
            }

            pub fn from_serum(name: &str) -> Option<Self> {
                Self::SERUM.iter().position(|n| *n == name).map(|i| Self::ALL[i])
            }
        }
    };
}

choices!(
    /// What an oscillator plays.
    OscKind {
        Wavetable = "Wavetable", "kOsc_WT";
        Sample = "Sample", "kOsc_Sample";
        Multisample = "Multisample", "kOsc_MultiSample";
        Granular = "Granular", "kOsc_Granular";
        Spectral = "Spectral", "kOsc_Spectral";
    }
);

choices!(
    /// What an oscillator's warp knob does. The first group bends the phase,
    /// the second shapes the wave, the third takes another source.
    Warp {
        Off = "Off", "kNoWarp";
        Sync = "Sync", "kSync";
        BendPos = "Bend +", "kBendPos";
        BendNeg = "Bend -", "kBendNeg";
        BendBoth = "Bend +/-", "kBendPosNeg";
        Pwm = "PWM", "kPWM";
        AsymPos = "Asym +", "kASYMPos";
        AsymNeg = "Asym -", "kASYMNeg";
        AsymBoth = "Asym +/-", "kASYMPosNeg";
        Flip = "Flip", "kFlip";
        Mirror = "Mirror", "kMirror";
        Remap1 = "Remap 1", "kRemap_1";
        Remap2 = "Remap 2", "kRemap_2";
        Remap3 = "Remap 3", "kRemap_3";
        Remap4 = "Remap 4", "kRemap_4";
        Quantize = "Quantize", "kQuantize";
        OddEven = "Odd/Even", "kEvenOdd";
        SelfPd = "PD (self)", "kSelfPD";
        Dlm = "DLM", "kDLM";
        LowPass = "Low-pass", "kFilterLPF";
        HighPass = "High-pass", "kFilterHPF";
        Tube = "Tube", "kDistTube";
        SoftClip = "Soft clip", "kDistSoftClip";
        HardClip = "Hard clip", "kDistHardClip";
        Diode1 = "Diode 1", "kDistDiode1";
        Diode2 = "Diode 2", "kDistDiode2";
        LinFold = "Linear fold", "kDistLinFold";
        SinFold = "Sine fold", "kDistSinFold";
        ZeroSquare = "Zero-square", "kDistZeroSquare";
        Asym = "Asym drive", "kDistAsym";
        Rectify = "Rectify", "kDistRectify";
        SineShaper = "Sine shaper", "kDistSineShaper";
        StompBox = "Stomp box", "kDistStompBox";
        TapeSat = "Tape sat", "kDistTapeSat";
        SoftSat = "Soft sat", "kDistSoftSat";
        FmA = "FM (next osc)", "kFM_OSC";
        FmB = "FM (other osc)", "kFM_OSC2";
        FmNoise = "FM (noise)", "kFM_NOISE";
        FmSub = "FM (sub)", "kFM_SUB";
        FmFilter1 = "FM (filter 1)", "kFM_FILT1";
        FmFilter2 = "FM (filter 2)", "kFM_FILT2";
        FmxA = "Exp FM (next osc)", "kFMX_OSC";
        FmxB = "Exp FM (other osc)", "kFMX_OSC2";
        FmxNoise = "Exp FM (noise)", "kFMX_NOISE";
        FmxSub = "Exp FM (sub)", "kFMX_SUB";
        FmxFilter1 = "Exp FM (filter 1)", "kFMX_FILT1";
        FmxFilter2 = "Exp FM (filter 2)", "kFMX_FILT2";
        FmpA = "Linear FM (next osc)", "kFMP_OSC";
        FmpB = "Linear FM (other osc)", "kFMP_OSC2";
        FmpNoise = "Linear FM (noise)", "kFMP_NOISE";
        FmpSub = "Linear FM (sub)", "kFMP_SUB";
        FmpFilter1 = "Linear FM (filter 1)", "kFMP_FILT1";
        FmpFilter2 = "Linear FM (filter 2)", "kFMP_FILT2";
        PdA = "PD (next osc)", "kPD_OSC";
        PdB = "PD (other osc)", "kPD_OSC2";
        PdNoise = "PD (noise)", "kPD_NOISE";
        PdSub = "PD (sub)", "kPD_SUB";
        PdFilter1 = "PD (filter 1)", "kPD_FILT1";
        PdFilter2 = "PD (filter 2)", "kPD_FILT2";
        AmA = "AM (next osc)", "kAM_OSC";
        AmB = "AM (other osc)", "kAM_OSC2";
        AmNoise = "AM (noise)", "kAM_NOISE";
        AmSub = "AM (sub)", "kAM_SUB";
        AmFilter1 = "AM (filter 1)", "kAM_FILT1";
        AmFilter2 = "AM (filter 2)", "kAM_FILT2";
        RmA = "RM (next osc)", "kRM_OSC";
        RmB = "RM (other osc)", "kRM_OSC2";
        RmNoise = "RM (noise)", "kRM_NOISE";
        RmSub = "RM (sub)", "kRM_SUB";
        RmFilter1 = "RM (filter 1)", "kRM_FILT1";
        RmFilter2 = "RM (filter 2)", "kRM_FILT2";
        // spectral oscillators only
        SpecDetune = "Spectral detune", "kDetune";
        SpecSmear = "Smear", "kSmear";
        SpecSpread = "Spread", "kSpread";
        SpecAddHarm = "Add harmonics", "kAddharmonics";
        SpecAddSub = "Add subharmonics", "kAddsubharmonics";
        SpecGate = "Spectral gate", "kGate";
        SpecRobot = "Robotize", "kRobotize";
        SpecShift = "Spectral shift", "kSpectralShift";
        SpecPeak = "Peak follow", "kPeakFollow";
        SpecShepard = "Shepard", "kShepardNarrow";
        SpecComb = "Spectral comb", "kSpectralComb";
        SpecPitch = "Spectral pitch", "kSpectralPitchShift";
        SpecTwist = "Phase twist", "kSpectralPhaseTwist";
        SpecFormant = "Formant shift", "kSpectralFormantShift";
        VocodeA = "Vocode (next osc)", "kVocode_OSC";
        VocodeB = "Vocode (other osc)", "kVocode_OSC2";
        VocodeNoise = "Vocode (noise)", "kVocode_NOISE";
        VocodeSub = "Vocode (sub)", "kVocode_SUB";
        VocodeFilter1 = "Vocode (filter 1)", "kVocode_FILT1";
        VocodeFilter2 = "Vocode (filter 2)", "kVocode_FILT2";
        MaskA = "Mask (next osc)", "kMask_OSC";
        MaskB = "Mask (other osc)", "kMask_OSC2";
        MaskNoise = "Mask (noise)", "kMask_NOISE";
        MaskSub = "Mask (sub)", "kMask_SUB";
        MaskFilter1 = "Mask (filter 1)", "kMask_FILT1";
        MaskFilter2 = "Mask (filter 2)", "kMask_FILT2";
    }
);

/// Where a cross-source warp takes its signal from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossSource {
    /// The first of the other two oscillators (A: B, B: A, C: A).
    Next,
    /// The second of them (A: C, B: C, C: B).
    Other,
    Noise,
    Sub,
    Filter1,
    Filter2,
}

impl CrossSource {
    const ALL: [Self; 6] = [Self::Next, Self::Other, Self::Noise, Self::Sub, Self::Filter1, Self::Filter2];
}

/// What a cross-source warp does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossKind {
    Fm,
    FmExp,
    FmLinear,
    Pd,
    Am,
    Rm,
}

impl Warp {
    /// The cross-modulation behind this mode, if it takes another source.
    pub fn cross(self) -> Option<(CrossKind, CrossSource)> {
        let first = Warp::FmA as u8;
        let i = self as u8;
        if i < first || i > Warp::RmFilter2 as u8 {
            return None;
        }
        let i = i - first;
        let kind = [CrossKind::Fm, CrossKind::FmExp, CrossKind::FmLinear, CrossKind::Pd, CrossKind::Am, CrossKind::Rm][(i / 6) as usize];
        Some((kind, CrossSource::ALL[(i % 6) as usize]))
    }

    /// The source whose spectrum it follows: with its loudness (vocoder) or
    /// only as an opening (mask).
    pub fn listens(self) -> Option<(bool, CrossSource)> {
        let i = (self as u8).checked_sub(Warp::VocodeA as u8)?;
        Some((i < 6, CrossSource::ALL[(i % 6) as usize]))
    }

    /// The other signal this mode needs, whatever for.
    pub fn source(self) -> Option<CrossSource> {
        self.cross().map(|c| c.1).or(self.listens().map(|l| l.1))
    }

    /// Whether it does something to an oscillator of a kind. Bending the
    /// phase takes a cycle to bend; partials only the spectral one has.
    pub fn suits(self, kind: OscKind) -> bool {
        let cycle = self.is_phase() && self.cross().is_none() && !matches!(self, Warp::SelfPd | Warp::Dlm);
        match kind {
            OscKind::Wavetable => !self.is_spectral(),
            OscKind::Spectral => !cycle || self == Warp::Mirror,
            _ => !self.is_spectral() && !cycle,
        }
    }

    /// Bends the read position (everything else shapes the wave after it).
    pub fn is_phase(self) -> bool {
        let i = self as u8;
        (i >= Warp::Sync as u8 && i <= Warp::Dlm as u8) || self.cross().is_some_and(|(k, _)| !matches!(k, CrossKind::Am | CrossKind::Rm))
    }

    pub fn is_spectral(self) -> bool {
        self as u8 >= Warp::SpecDetune as u8
    }

    /// Modes of Serum's that only a similar one plays.
    pub fn stands_in(name: &str) -> bool {
        matches!(name, "kPeakOctaveUp" | "kPeakOctaveDown" | "kPeakHarmUp" | "kPeakHarmDown" | "kPeakHarmSweep")
    }

    /// Aliases Serum uses that land on the same thing here.
    pub fn read(name: &str) -> Option<Self> {
        if let Some(w) = Self::from_serum(name) {
            return Some(w);
        }
        Some(match name {
            "kOff" | "kNone" => Warp::Off,
            "kFlip_" | "kFLIP" => Warp::Flip,
            "kMIRROR" | "kMirrorWarp" => Warp::Mirror,
            "kOddEven" => Warp::OddEven,
            n if Self::stands_in(n) => Warp::SpecPeak,
            "kShepardFilter" => Warp::SpecShepard,
            "kSpectralPitchShiftNew" => Warp::SpecPitch,
            _ => return None,
        })
    }
}

choices!(
    /// How unison voices spread over the detune range.
    UniMode {
        Linear = "Linear", "kDetuneLinear";
        Super = "Super", "kDetuneSuper";
        Exp = "Exp", "kDetuneExp";
        Inv = "Inverse", "kDetuneInv";
        Random = "Random", "kDetuneRandom";
    }
);

choices!(
    /// Transpositions stacked over the unison voices.
    UniStack {
        Off = "No stack", "kOff";
        Oct1 = "12 (1x)", "kOctave1";
        Oct2 = "12 (2x)", "kOctave2";
        Oct3 = "12 (3x)", "kOctave3";
        Fifth1 = "12+7 (1x)", "kOctaveFifth1";
        Fifth2 = "12+7 (2x)", "kOctaveFifth2";
        Fifth3 = "12+7 (3x)", "kOctaveFifth3";
        Center12 = "Center -12", "kCenter12";
        Center24 = "Center -24", "kCenter24";
    }
);

choices!(LoopMode {
    Off = "One shot", "kOneShot";
    Forward = "Forward", "kForward";
    PingPong = "Ping-pong", "kPingPong";
    Reverse = "Reverse", "kReverse";
    Tailed = "Tailed", "kTailed";
});

choices!(GrainWindow {
    Hann = "Hann", "kWindowHann";
    Welch = "Welch", "kWindowWelch";
    Gaussian = "Gaussian", "kWindowGaussian";
    Blackman = "Blackman-Harris", "kWindowBlackmanHarris";
    Sinc = "Sinc", "kWindowSinc";
    Tukey = "Tukey", "kWindowTukey";
    Triangle = "Triangle", "kWindowTriangle";
    Trapezoid = "Trapezoid", "kWindowTrapezoid";
    ExpDec = "Decay", "kWindowExpDec";
    ExpDecRev = "Swell", "kWindowExpDecRev";
});

choices!(SubShape {
    Sine = "Sine", "kSine";
    RoundRect = "Round square", "kRoundRect";
    Triangle = "Triangle", "kTriangle";
    Saw = "Saw", "kSaw";
    Square = "Square", "kSquare";
    Pulse = "Pulse", "kPulse";
});

choices!(NoiseKind {
    White = "White", "White";
    Pink = "Pink", "Pink";
    Brown = "Brown", "Brown";
    Geiger = "Geiger", "Geiger";
    Sample = "Sample", "Sample";
});

choices!(
    /// Filter models, grouped by what they are built from.
    FilterKind {
        MgL6 = "MG Low 6", "MgL6";
        MgL12 = "MG Low 12", "MgL12";
        MgL18 = "MG Low 18", "MgL18";
        MgL24 = "MG Low 24", "MgL24";
        L6 = "Low 6", "L6";
        L12 = "Low 12", "L12";
        L18 = "Low 18", "L18";
        L24 = "Low 24", "L24";
        H6 = "High 6", "H6";
        H12 = "High 12", "H12";
        H18 = "High 18", "H18";
        H24 = "High 24", "H24";
        B12 = "Band 12", "B12";
        B24 = "Band 24", "B24";
        P12 = "Peak 12", "P12";
        P24 = "Peak 24", "P24";
        N12 = "Notch 12", "N12";
        N24 = "Notch 24", "N24";
        LH12 = "Low + High 12", "LH12";
        LB12 = "Low + Band 12", "LB12";
        LP12 = "Low + Peak 12", "LP12";
        LN12 = "Low + Notch 12", "LN12";
        HB12 = "High + Band 12", "HB12";
        HP12 = "High + Peak 12", "HP12";
        HN12 = "High + Notch 12", "HN12";
        BP12 = "Band + Peak 12", "BP12";
        BN12 = "Band + Notch 12", "BN12";
        PP12 = "Peak + Peak 12", "PP12";
        PN12 = "Peak + Notch 12", "PN12";
        NN12 = "Notch + Notch 12", "NN12";
        LBH12 = "Morph L/B/H 12", "LBH12";
        LBH24 = "Morph L/B/H 24", "LBH24";
        LPH12 = "Morph L/P/H 12", "LPH12";
        LPH24 = "Morph L/P/H 24", "LPH24";
        LNH12 = "Morph L/N/H 12", "LNH12";
        LNH24 = "Morph L/N/H 24", "LNH24";
        BPN12 = "Morph B/P/N 12", "BPN12";
        BPN24 = "Morph B/P/N 24", "BPN24";
        CombP = "Comb +", "CombP";
        CombN = "Comb -", "CombN";
        CombLP = "Comb low +", "CombL6P";
        CombLN = "Comb low -", "CombL6N";
        CombHP = "Comb high +", "CombH6P";
        CombHN = "Comb high -", "CombH6N";
        CombHLP = "Comb HL +", "CombHL6P";
        CombHLN = "Comb HL -", "CombHL6N";
        FlangeP = "Flange +", "FlangeP";
        FlangeN = "Flange -", "FlangeN";
        FlangeLP = "Flange low +", "FlangeL6P";
        FlangeLN = "Flange low -", "FlangeL6N";
        FlangeHP = "Flange high +", "FlangeH6P";
        FlangeHN = "Flange high -", "FlangeH6N";
        FlangeHLP = "Flange HL +", "FlangeHL6P";
        FlangeHLN = "Flange HL -", "FlangeHL6N";
        FlangePhase = "Flange-phase HL +", "FlangePhase12HL6P";
        Phase12P = "Phase 12 +", "Phase12P";
        Phase12N = "Phase 12 -", "Phase12N";
        Phase24P = "Phase 24 +", "Phase24P";
        Phase24N = "Phase 24 -", "Phase24N";
        Phase36P = "Phase 36 +", "Phase36P";
        Phase36N = "Phase 36 -", "Phase36N";
        Phase48P = "Phase 48 +", "Phase48P";
        Phase48N = "Phase 48 -", "Phase48N";
        Phase48LP = "Phase 48 low +", "Phase48L6P";
        Phase48LN = "Phase 48 low -", "Phase48L6N";
        Phase48HP = "Phase 48 high +", "Phase48H6P";
        Phase48HN = "Phase 48 high -", "Phase48H6N";
        Phase48HLP = "Phase 48 HL +", "Phase48HL6P";
        Phase48HLN = "Phase 48 HL -", "Phase48HL6N";
        LowEq6 = "Low EQ 6", "LEQ6";
        LowEq12 = "Low EQ 12", "LEQ12";
        BandEq12 = "Band EQ 12", "BEQ12";
        HighEq6 = "High EQ 6", "HEQ6";
        HighEq12 = "High EQ 12", "HEQ12";
        RingMod = "Ring mod", "RM";
        RingMod2 = "Ring mod x2", "RMT";
        SampHold = "Sample & hold", "SNH1";
        SampHoldN = "Sample & hold -", "SNH2";
        Combs = "Combs", "Combs";
        Allpasses = "All-passes", "Allpasses";
        Reverb = "Reverb", "Reverb1";
        French = "French LP", "FrenchLP";
        German = "German LP", "ZDF_A";
        AddBass = "Add bass", "ADD_BASS";
        Formant1 = "Formant 1", "FormantONE";
        Formant2 = "Formant 2", "FormantTWO";
        Formant3 = "Formant 3", "FormantTWB";
        BandReject = "Band reject", "BandReject";
        DistComb1Lp = "Dist comb 1 LP", "DistComb1LP";
        DistComb1Bp = "Dist comb 1 BP", "DistComb1BP";
        DistComb2Lp = "Dist comb 2 LP", "DistComb2LP";
        DistComb2Bp = "Dist comb 2 BP", "DistComb2BP";
        ScreamLp = "Scream LP", "Scream3LP";
        ScreamBp = "Scream BP", "Scream3BP";
        Wasp = "Wasp", "Wsp";
        DjMixer = "DJ mixer", "DJMixer";
        Diffuser = "Diffuser", "Diffuser";
        Ladder = "MG Ladder", "LadderMg";
        AcidLadder = "Acid ladder", "LadderAcid";
        EmsLadder = "EMS ladder", "LadderEMS";
        DirtyMg = "MG dirty", "DirtyMg";
        Comb2 = "Comb 2", "Comb2";
        ExpMm = "Expander MM", "Exp";
        ExpBp = "Expander BP", "ExpBPF";
        PzSvf = "PZ SVF", "PZ_SVF";
    }
);

impl FilterKind {
    pub fn read(name: &str) -> Option<Self> {
        Self::from_serum(name).or(match name {
            "Scream" => Some(FilterKind::ScreamLp),
            "French" | "FRENCH_LP" => Some(FilterKind::French),
            "BEQ6" => Some(FilterKind::BandEq12),
            _ => None,
        })
    }

    /// What the VAR knob is called for this type ("" if it does nothing).
    pub fn var_name(self) -> &'static str {
        use FilterKind::*;
        let i = self as u8;
        match self {
            _ if i <= N24 as u8 => "Fat",
            _ if i <= NN12 as u8 => "Freq 2",
            _ if i <= BPN24 as u8 => "Morph",
            CombLP | CombLN | FlangeLP | FlangeLN | Phase48LP | Phase48LN => "LP freq",
            CombHP | CombHN | FlangeHP | FlangeHN | Phase48HP | Phase48HN => "HP freq",
            CombHLP | CombHLN | FlangeHLP | FlangeHLN | FlangePhase | Phase48HLP | Phase48HLN => "HL width",
            LowEq6 | LowEq12 | BandEq12 | HighEq6 | HighEq12 => "dB +/-",
            RingMod2 => "Spread",
            Combs | Allpasses | Reverb => "Damp",
            French => "Boeuf",
            AddBass => "Thru",
            Formant1 | Formant2 | Formant3 => "Formant",
            BandReject => "Width",
            DistComb1Lp | DistComb1Bp | DistComb2Lp | DistComb2Bp => "Comb freq",
            ScreamLp | ScreamBp => "Scream",
            Wasp => "Morph",
            Diffuser => "Stages",
            Ladder | AcidLadder | EmsLadder | PzSvf => "Smooth",
            DirtyMg => "Pain",
            Comb2 => "Freq 2",
            ExpMm => "Mix",
            _ => "Var",
        }
    }
}

choices!(LfoKind {
    Normal = "Normal", "Normal";
    Path = "Path", "Path";
    Lorenz = "Lorenz", "Lorenz";
    Rossler = "Rossler", "Rossler";
    RandomSh = "Random S&H", "RandomSH";
});

choices!(LfoMode {
    Free = "Free", "Free";
    Retrig = "Retrig", "Retrig";
    Envelope = "Envelope", "Envelope";
});

choices!(
    /// Where a sound source goes.
    RouteTo {
        Filter = "Filter", "kRoutingDestFilter";
        Main = "Main", "kRoutingDestMaster";
        Direct = "Direct", "kRoutingDestDirect";
        None = "None", "kRoutingDestNone";
    }
);

choices!(ArpShape {
    Up = "Up", "Up";
    Down = "Down", "Down";
    UpDown = "Up-down", "UpDown";
    DownUp = "Down-up", "DownUp";
    UpAndDown = "Up & down", "UpAndDown";
    DownAndUp = "Down & up", "DownAndUp";
    Converge = "Converge", "Converge";
    Diverge = "Diverge", "Diverge";
    ConvAndDiv = "Con & diverge", "ConvAndDiv";
    ThumbUp = "Thumb up", "ThumbUp";
    ThumbUD = "Thumb up-down", "ThumbUD";
    Played = "As played", "Played";
    Chord = "Chord", "Chord";
    Rand = "Random", "Rand";
    RandOnce = "Random once", "RandOnce";
    RandDrift = "Random drift", "RandDrift";
    RandNoDup = "Random other", "RandNoDup";
    Pattern = "Pattern", "Pattern";
});

choices!(DistMode {
    Tube = "Tube", "kTube";
    SoftClip = "Soft clip", "kSoftClip";
    HardClip = "Hard clip", "kHardClip";
    Diode1 = "Diode 1", "kDiode1";
    Diode2 = "Diode 2", "kDiode2";
    LinFold = "Linear fold", "kLinFold";
    SinFold = "Sine fold", "kSinFold";
    ZeroSquare = "Zero-square", "kZeroSquare";
    Downsample = "Downsample", "kDownsample";
    Asym = "Asym", "kAsym";
    Rectify = "Rectify", "kRectify";
    XShaper = "X-shaper", "kXShaper";
    XShaperAsym = "X-shaper asym", "kXShaperAsym";
    SineShaper = "Sine shaper", "kSineShaper";
    StompBox = "Stomp box", "kStompBox";
    TapeSat = "Tape sat", "kTapeSat";
    SoftSat = "Soft sat", "kSoftSat";
    Overdrive = "Overdrive", "kOverdrive";
});

choices!(ReverbKind {
    Plate = "Plate", "kPlate";
    Hall = "Hall", "kHall";
    Vintage = "Vintage", "kVintage";
    Nitrous = "Nitrous", "kAbyss";
    Basin = "Basin", "kSpace";
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_warps_line_up() {
        assert_eq!(Warp::FmA.cross(), Some((CrossKind::Fm, CrossSource::Next)));
        assert_eq!(Warp::PdNoise.cross(), Some((CrossKind::Pd, CrossSource::Noise)));
        assert_eq!(Warp::RmFilter2.cross(), Some((CrossKind::Rm, CrossSource::Filter2)));
        assert_eq!(Warp::SoftSat.cross(), None);
        assert!(Warp::Sync.is_phase() && Warp::FmB.is_phase() && !Warp::AmA.is_phase() && !Warp::Tube.is_phase());
        assert!(!Warp::RmFilter2.is_spectral() && Warp::SpecDetune.is_spectral());
        assert_eq!(Warp::VocodeSub.listens(), Some((true, CrossSource::Sub)));
        assert_eq!(Warp::MaskFilter2.source(), Some(CrossSource::Filter2));
        assert_eq!(Warp::Tube.source(), None);
        for (w, kinds) in [(Warp::Sync, "W"), (Warp::Mirror, "WP"), (Warp::Tube, "WSMGP"), (Warp::SelfPd, "WSMGP"), (Warp::FmpSub, "WSMGP"), (Warp::SpecSmear, "P"), (Warp::Off, "WSMGP")] {
            let suits: String = OscKind::ALL.iter().zip("WSMGP".chars()).filter(|(k, _)| w.suits(**k)).map(|(_, c)| c).collect();
            assert_eq!(suits, kinds, "{w:?}");
        }
    }

    #[test]
    fn serum_names_are_unique() {
        for list in [Warp::ALL.iter().map(|w| w.serum()).collect::<Vec<_>>(), FilterKind::ALL.iter().map(|w| w.serum()).collect()] {
            let mut l = list.clone();
            l.sort();
            l.dedup();
            assert_eq!(l.len(), list.len());
        }
    }
}
