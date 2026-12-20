# ID audio MML

`Track.lower` turns an already-normalized monophonic note/rest sequence
into MIDI pitch, start tick and duration. A whole note is 64 ticks;
denominators are 1, 2, 4, 8, 16 and 32, with an optional dot adding one
half of the original length. Rests contribute to elapsed time, including
at the end, but never generate an event. There are at most 128 tokens.

Octave 4, pitch class 0 is middle C (MIDI 60). Supported octaves are 0–8
and pitch classes are C=0 through B=11. The caller must normalize
accidentals first. This is a typed lowering step, not an MML source
parser, sequencer, browser audio hook or tempo engine.
