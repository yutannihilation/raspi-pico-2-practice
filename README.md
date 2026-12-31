# raspi-pico-2-practice

Practice programs for the Raspberry Pi Pico 2 (RP2350), written in Rust with
[Embassy](https://embassy.dev/).

The main topic is **driving a 7-segment LED through a 74HC595 shift register
using PIO**, so that the CPU does almost nothing while the LED is refreshed. The
rest are small warm-ups.

| Binary | What it does | Pins |
|---|---|---|
| `blinky` | Blinks the on-board LED. | GPIO25 (on-board LED) |
| `rotary_encoder` | Blinks the on-board LED; a rotary encoder (read via PIO) changes the speed. | GPIO4, GPIO5 (encoder), GPIO25 |
| `shift_register_595` | Counts up in binary on the 8 outputs of a 74HC595, driven by a PIO program. | GPIO2, GPIO3, GPIO4 |
| `shift_register_595_pwm` | Sets a different brightness for each of the 8 outputs (software PWM on top of the same PIO program). | GPIO2, GPIO3, GPIO4 |

## The big picture

![Data path from the Rust code to the 7-segment LED](docs/overview.svg)

A 7-segment LED needs 8 wires (7 segments and the dot). A 74HC595 reduces this
to 3 wires: you feed it the 8 bits one by one, then tell it to show them.

| Pico 2 | 74HC595 | Role |
|---|---|---|
| GPIO2 | SER (pin 14) | Data: the next bit to take in. |
| GPIO4 | SRCLK (pin 11) | Shift clock: on its rising edge, the chip takes in SER and moves the bits it already holds by one position. |
| GPIO3 | RCLK (pin 12) | Latch: on its rising edge, the 8 bits are copied to the output pins QA–QH. |
| GND | OE (pin 13) | The outputs are always enabled. |
| Vcc | SRCLR (pin 10) | The shift register is never cleared. |

The bits can be shifted in without the LED flickering, because the outputs only
change when the latch is raised.

Which segment lights up for which bit depends on how you wire QA–QH to the LED.
The figures in this README assume QA→a, QB→b, …, QG→g, QH→dp, and that a HIGH
output turns the segment on (a common-cathode LED).

## How the PIO program drives the shift register

The whole protocol is 5 instructions ([`pio/shift_register.pio`](pio/shift_register.pio)):

```
.program shift_register
.side_set 2

    pull  block     side 0b00
    set   x, 7      side 0b00
loop:
    out   pins, 1   side 0b00
    jmp   x-- loop  side 0b10
    nop             side 0b01
```

Every instruction takes exactly one PIO clock cycle, and does two things at
once: its own job, and a *side-set*, which sets the clock and latch pins
(`0b10` = SRCLK HIGH, `0b01` = RCLK HIGH, `0b00` = both LOW).

| Instruction | Its own job | Side-set |
|---|---|---|
| `pull block` | Take a word from the TX FIFO. If the FIFO is empty, wait here. | Both LOW (this ends the latch pulse). |
| `set x, 7` | Prepare a counter for 8 bits. | Both LOW. |
| `out pins, 1` | Put the next bit on SER. | SRCLK LOW. |
| `jmp x-- loop` | Go back to `out` 7 times. | SRCLK HIGH: the 74HC595 takes in the bit. |
| `nop` | Nothing. | RCLK HIGH: the 74HC595 shows the 8 bits. |

The figure below is what an emulator produces for this program when
`0b1011_0110` is sent. Follow one bit, e.g. `b0`, from the SER line into QA and
then down to QH.

![Timing of the PIO program](docs/pio-timing.svg)

Things to notice:

- SER changes on `out`, and SRCLK rises one cycle later on `jmp`, so the data is
  always stable when the chip samples it.
- The bits are sent LSB first, and the first bit travels the farthest. So **bit
  0 ends up in QH and bit 7 in QA**. Written as a binary literal, the byte reads
  as QA…QH from left to right: `0b1011_0110` → QA=1, QB=0, QC=1, …
- A byte takes 19 PIO cycles. The PIO clock is the system clock (150 MHz)
  divided by `clock_divider`: 12.7 µs per byte with the divider of 100 used in
  `shift_register_595_pwm`, 1.27 ms with the 10,000 used in `shift_register_595`.
- Only the lower 8 bits of the word are used. The rest are thrown away by the
  next `pull`.

## How this saves CPU cycles

### 1. Sending a byte costs one register write

Without PIO, the CPU has to produce the waveform above by itself
("bit-banging"): write a pin, wait, write a pin, wait… It is either stuck in a
busy loop for the whole transfer, or interrupted by a timer for every edge.

With PIO, the CPU writes the byte to the TX FIFO and is done. The state machine
is separate hardware with its own clock; it produces the same waveform while the
CPU runs other tasks or sleeps.

![CPU work needed to send one byte](docs/cpu-one-byte.svg)

As a bonus, the timing no longer depends on what the CPU is doing. An interrupt
or a slow task can delay when a byte *starts*, but never stretches a clock pulse
in the middle of it.

### 2. Dimming needs a send only when the pattern changes

A shift register output is either on or off. To get a brightness in between
(e.g. to fade a segment in and out), the output has to be switched on and off
faster than the eye can see (PWM). Here, one period is 255 ticks of 10 µs
(2.55 ms, about 390 Hz), and output `i` is on for the first `pwm_levels[i]`
ticks.

The straightforward way is to wake up on every tick, work out the 8 bits, and
send them: 255 sends per period. But between two ticks, the bits are usually the
same. [`PwmData::reflect()`](src/pwm.rs) sorts the 8 levels once, and turns them
into at most 9 steps of "send this pattern, then sleep for this many ticks". The
task that refreshes the LED just replays the steps.

![Software PWM of 8 outputs with a handful of sends per period](docs/pwm-steps.svg)

### Put together

Per PWM period of 8 outputs with individual brightness:

| | CPU has to… |
|---|---|
| Bit-banging, on every tick | make 255 × 26 = 6,630 timed pin writes |
| PIO, on every tick | make 255 FIFO writes |
| PIO, on change (this repository) | make at most 9 FIFO writes (5 in the example above) |

These are counts of what the CPU must do, not measurements.

## Build and run

You need a debug probe (e.g. a [Raspberry Pi Debug Probe](https://www.raspberrypi.com/products/debug-probe/))
and [probe-rs](https://probe.rs/).

```bash
rustup target add thumbv8m.main-none-eabihf
```

```bash
cargo run --release --bin shift_register_595
```

`cargo run` flashes the binary and shows the `defmt` logs (see `runner` in
[`.cargo/config.toml`](.cargo/config.toml)).

## Known limitations

- **`send()` doesn't wait.** It writes to the TX FIFO even when it is full (4
  words), in which case the byte is silently dropped. It is fine at the current
  rates; use `sm.tx().wait_push(v).await` if you send faster.
- **A PWM tick (10 µs) is shorter than a byte (12.7 µs).** With a divider of
  100, two steps that are 1 tick apart reach the outputs 12.7 µs apart, so that
  step lasts 27% longer than it should. A smaller `clock_divider` fixes this, as
  long as the wiring can keep up with the faster clock.
- **The PWM period is a bit longer than 2.55 ms.** Each step sleeps for a
  duration (`Timer::after`), so the time spent between the sleeps adds up.
  Sleeping until a deadline (`Timer::at`) would remove the drift.

## References

- [Embassy examples for RP235x](https://github.com/embassy-rs/embassy/tree/main/examples/rp235x)
- [RP2350 datasheet](https://datasheets.raspberrypi.com/rp2350/rp2350-datasheet.pdf), the chapter on PIO
- [SN74HC595 datasheet](https://www.ti.com/lit/ds/symlink/sn74hc595.pdf)
- [The article the PIO program is based on](https://jhalfmoon.com/dbc/2021/12/14/pico%e4%b8%89%e6%98%a72-pico-c-c-sdk%e3%81%a774hc595%e6%8e%a5%e7%b6%9a%e3%80%81pio%e5%88%b6%e5%be%a1%e7%b7%a8%e5%8d%98%e5%93%81/) (Japanese)
