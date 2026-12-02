# dvd.vox

A modular voice processor. Six slots in a chain, each holds one module. Every
module value can take one modulation source. MIDI notes play the carrier and
tune the pitch, shift, ring and comb modules. **ERRORS** makes the chain itself
misread: on the 1/16 grid, slots skip, loop or drop out.

Part of the DVD release. Sister of dvd.fx and dvd.read. Rust + [nih-plug](https://github.com/robbert-vdh/nih-plug).
Formats: VST3 and CLAP, Windows x64 (Linux/macOS build from source). No latency.

## New in 0.4

**TALK machines.** TALK is now four different machines, not presets:

| Machine | A | B | C | D | What it is |
|---|---|---|---|---|---|
| SPELL | speed | crunch | chirp | rate | toy speech chip: 10 poles at 4..12 kHz, coarse tables, 16 loudness steps, chirp excitation, 8 bit DAC, no anti-image filter |
| RADIO | pitch | bit err | v/uv | band | 2400 bit/s radio codec: 22.5 ms frames coded into 54 bits, own pitch or carrier, hard voicing decision, bit errors on the channel |
| TALKBOX | tube | mouth | leak | drive | the carrier through a driver and a tube into a rubbery mouth filter, some voice leaks into the mic |
| CLEAN | order | bits | air | frame | the old high resolution LPC talker |

**ERRORS on a grid.** GRID picks 1/4, 1/8 or 1/16 (on 1/16 errors come in bursts of
2..4). A hit takes fresh audio and plays pieces of it in time: repeat, ratchet,
fade, pitch drop, reverse, stretch, a jump back one disc turn, or a gap. Devices
can also be skipped. The status line says what is happening.

**GLITCH mod device.** A small picture (disc, bars, grid, clouds) breaks on every
1/16; a red read line crosses it. GL = brightness under the line, GJ = how much
it jumps there. Buttons: read speed, picture, damage.

**Build.** `./release.sh` builds the Windows VST3/CLAP and puts both zips in the
`dist/` folder (or `$DVD_OUT`); `./release.sh --shots` also renders fresh screenshots.

## The window (0.3)

90s text-installer colours, everything drawn on a 640x426 pixel grid at 2x.
Top: the chain (IN, CARRIER, six slots, OUT); click a device to open it below.
The big editor has MODELS (presets), a picture of the device, a strip that shows
what happens over time (TALK: the frames it holds as a red staircase), and one
small display per control that draws what the control does. Drag a display to
change it, the chip under it picks a mod source. Each device and mod window has
a LOOK button: LINES, PATTERN, DOTS or DITHER. Hover anything and the bottom
line says what it is.

## Modules

| Module | A | B | C | D | What it is |
|---|---|---|---|---|---|
| VOCODER | formant | band err | air | emph | channel vocoder, 4..32 bands (see CARRIER) |
| TALK | order | bits | air | frame | LPC talker: old toy speech chips and talker pedals |
| PITCH | semi | grain | glitch | detune | delay-line splice shifter like an early harmonizer |
| SHIFT | hz | feedback | loop drv | spread | Bode frequency shifter, feedback = barber pole |
| RING | freq | shape | follow | bias | ring mod / AM, can track notes or the voice |
| DRIVE | drive | type | tone | bias | tanh > fold > rectify > crush |
| VOWEL | vowel | size | reso | stereo | three formant filters, a-e-i-o-u |
| COMB | tune | feedback | damp | spread | resonators on the held notes (up to 4) |
| READ | errors | length | jump | raw | disc read errors: held / muted / raw bursts, jumps back |

Things that only exist here:

- **Band errors** (VOCODER B): per 1/16 single bands freeze, drop out or read another band's address.
- **Note-tuned shift** (SHIFT + MIDI): the shift amount lands the voice's fundamental on the note, the overtones stay inharmonic. Autotune that sounds wrong on purpose.
- **Drive inside the shifter loop** (SHIFT C): every pass through the feedback gets dirtier.
- **Glitch splices** (PITCH C): 0 = smooth crossfades, 1 = hard splices with wrong grain sizes.
- **Chain misreads** (ERRORS): the chain as a disc with a bad read head.
- **misread LFO shape**: a ramp that sometimes sticks to an old value or jumps.

## Carrier (VOCODER and TALK)

Who plays it:
- **midi**: built-in poly synth (8 voices) played by MIDI. In your DAW: put dvd.vox on the vocal track, then route a MIDI track into it (its MIDI output set to that track / dvd.vox). No note held = the vocoder is silent.
- **voice**: follows the voice's pitch, snapped to KEY + SCALE. Robot without MIDI. Also gives PITCH / SHIFT / RING / COMB a note when none is held (hard autotune).
- **side**: sidechain input (a synth on another track).
- **self**: the voice is its own carrier.

What it sounds like: saw, sqr, choir, buzz, **efm** (the disc's own bitstream: pit and land runs of 3T..11T played at the note's pitch, DETUNE rescrambles it), noise.

**SPIN-UP**: every note starts low and climbs to its pitch like a disc drive spinning up, with a servo wobble while it locks.

**Styles**: one click to a sound people know (robot 83, detroit, talkbox, choir, whisper, drive). They set the carrier panel only, the chain stays.

Vocoder: bands, width (Q), attack, release, range. **RETRO**: one gentle filter
per band, RC style followers, a little bleed through every band, aliasing
carrier, soft clip.

## The VOICE display

One horizontal line per frequency band (24, low at the bottom), newest at the
right. Line thickness = level coming out. Grey = the voice as it came in, red =
where dvd.vox moved energy that was not there before. Unvoiced sounds are drawn
dotted, a misread tears the lines and shows an older piece.

## Modulation

Each of the 4 values per slot: source chip (click / right click / wheel) and a
bipolar depth bar (drag, right click resets). The red tick in a value bar is
where the modulation is right now.

Sources: LFO1, LFO2 (tempo synced, 13 rates, 8 shapes), S1, S2 (16-step rows,
own length and rate), ADSR (triggered by MIDI, voice onsets or S1), follower,
note, velocity, random per 1/16.

## Chain

Signal flows top to bottom. The arrows under a module move the slot up or down
(all its values and mod settings travel with it). Click the module name to pick
another. MIX per slot, MIX and OUT for the whole plugin.

## Build

```
cargo xtask bundle dvd_vox --release
cargo xtask bundle dvd_vox --release --target x86_64-pc-windows-gnu   # from Linux, needs mingw-w64
cargo run --release --example render -- voice.wav out_dir              # offline renders of every module
```

License: GPL-3.0-or-later (VST3 bindings). Font: VT323 (OFL).
