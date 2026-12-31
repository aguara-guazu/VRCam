# Tracking engine

Finds out where a phone is in a room, from its camera and its motion sensors: no
marks on the walls, no base stations and nobody else's service. It learns the
room while it moves through it, and knows it the next day.

It is a visual-inertial SLAM engine written for Nitro Cam, in Rust, with one
dependency that matters ([nalgebra](https://nalgebra.rs), for the matrices).
`android/` uses it through JNI. Nothing in it is of Android, though: it takes
gray images, the readings of a gyroscope and an accelerometer and the time of
each, wherever they come from.

## How it works

**Between two images** the sensors carry the phone: what they say is added up
once, in a way that can be corrected afterwards without going through it again.
That is also what tells the size of things, which one camera alone cannot know,
and which way is down.

**With each image** the points of the map that should be in sight are looked for
where they should be. Each one is a small square of the image it was found in.
It is turned and stretched as it would look from here, and moved until the light
matches: that places it to a fraction of a pixel, also when the image is not
sharp because the phone was moving. A filter puts that together with the sensors.
Every point has its own moment, because the sensor of a phone reads the image
row by row while the phone moves.

**When to believe an image.** In one that is blurred, or when the phone could be
anywhere, some points always seem to be somewhere: so it takes more of them the more
it doubts, and what only a part of them says counts less. Then it is better to say
that the phone is lost for a moment than to say that it is where it is not. In a sharp
image, with a good idea of where the phone is, a few points are enough: with a hand in
front there are no more.

**From time to time** an image becomes a *key*: it stays in the map, with new
points where there were none. Another thread makes everything agree: the last
keys each time, and all of them when something known comes back into sight.
Together with the places and the points, it finds out how the camera itself is:
focal length, center, the curve of the lens, where it is and how it is turned
with respect to the sensors, how late its images are and how long it takes to
read one. No phone says all that well enough.

**Points that move on their own** (somebody walking, a curtain, a screen) are
noticed because they do not go where the rest does, and that place is left alone
for a while.

**Finishing the map** goes over everything once more, looks again for each point
in every key that should see it, and keeps only the points, in their place. From
then on the room does not change under who uses it: that is what lets the
companion say once where the headset is in it. What is seen outside of the map
is added next to it and never moves it. The numbers of the camera do go on being
adjusted, each as much as it was in doubt and no farther: focusing and the heat change
them. When one image says that the phone jumped, and the sensors felt nothing of the
kind, only the place is believed, and not the speed that such a jump would mean.

**Finding the phone** in a room that is known takes one image and which way is
down. Each point has some *tags*, 256 comparisons of the light around it. Two
points of the image with a tag alike to two of the map are enough to say a place;
many are tried, and the one that explains the most is kept. Then the rest of what
should be seen from there is looked for, and only if enough of it is there the place is
believed. The same is done when the phone gets lost.

**The place now.** Images arrive late, and take some milliseconds of work. The
state after the last one is carried to the present with the readings that came
since, so there is a place for every reading of the sensors, 200 times a second
or more. What an image corrects is let out in 60 milliseconds, not at once.

## What is in it

| | |
| --- | --- |
| `live` | The door for a phone: sensors, camera and who asks where it is, each from its own thread |
| `engine` | What is done with each image: beginning, following, getting lost, being found |
| `track` | Follows the phone from image to image with the points of the map |
| `filter` | Where the phone is now, how fast it goes and what its sensors add on their own |
| `motion` | What the sensors say between two moments, and how sure that is |
| `patch` | What a point looks like, and where that is in another image |
| `image` | Gray images at several sizes, and the points worth following |
| `lanes` | Four numbers at a time, on a phone and on a computer |
| `camera` | How the lens draws the world on the sensor |
| `map` | The keys and the points |
| `mapper` | What enters the map and what leaves it; coming back to a place; finishing it |
| `bundle`, `dense` | Makes everything that was measured agree |
| `desk` | Where the map is worked on: in place, or in a thread of its own |
| `place` | Finds the phone in a known room from one image |
| `store` | A finished map as bytes |
| `tape` | What an engine was given, in a file |
| `jni` | What the app calls (feature `android`) |
| `geometry`, `hands` | Turns and poses; sharing work among threads |
| `sim` | A phone that moves as told, for the tests |

The world has Z up; the body is the one of the sensors, with the axes of
[Android](https://developer.android.com/develop/sensors-and-location/sensors/sensors_overview#sensors-coords);
the camera looks along Z, with Y down.

    let live = Live::new(rig, bundle::UNKNOWN)?;    // or Live::known(store::read(&bytes)?)
    live.gyro(time, turning);                       // from the thread of the sensors
    live.accel(time, pull);
    live.image(time, pyramid);                      // from the one of the camera
    live.at(time);                                  // from any: where it is and how it moves
    live.engine(|e| e.finish(2));                   // the room is learned
    live.engine(|e| e.keep());                      // and, once it is ready, e.kept()

## Building and testing

    cargo test --lib --profile quick --features android

For Android, `android/` builds it by itself. The profile `quick` is for working on
it: almost as fast to run as `release`, and much quicker to build.

The tests move a simulated phone around a simulated room, with the noise of real
sensors, images that are not sharp and a camera that is not known well: they check
that it is followed, that it gets lost and is found, that things that move do not
take it along, that a room is recognized another day, and that a map that was cut
or changed is not read.

## Measuring it

`slam-bench` goes through recordings with a known path and says how far from it the
engine is:

    cargo run --profile quick --features bench --bin slam-bench -- FOLDER A0 A1 --again

`--again` goes through each one a second time with the map that it left, as somebody
who already knows the room; `--split 0.5` makes the map with the first half only;
`--live 1` does it in real time, with the threads of a phone. The rest is in the
first lines of `src/bin/bench.rs`.

One run says little: a hair of difference in a reading changes which images are kept,
and with it all that follows. In the hard recordings that alone is as much as many
improvements. To compare two versions, use several draws of luck (`--dice 1`, `2`…) of
several recordings, and look at what is *lost* together with what is *wrong*: any of
them gets better at the cost of the other.

It reads the recordings of the benchmark that ZJU and SenseTime made with real phones
([page](http://www.zjucvg.net/eval-vislam/),
[paper](http://www.cad.zju.edu.cn/home/gfzhang/projects/vrih-vislam-benchmark.pdf)):
a Xiaomi Mi 8 in the A series and an iPhone X in the B series, with the path measured
by a VICON system. They are not part of this repository, and their page states no
license: they were only used to measure.

It also reads tapes.

### Tapes

`Live::record` keeps in a file everything the engine is given and what it answers. The
same can then be gone through on a computer, again and again, with another version. The
app does it only when it is asked to, and only in debug builds. A tape has what the
camera saw. It takes up to 2 GB, some three minutes.

## Results

Measured on 2026-12-30, on a desktop computer, with the recordings of the benchmark.

The engine was made with these same recordings at hand: in a new one it may do a
little worse.

### By the book

What the [tool of the benchmark](https://github.com/zju3dv/eval-vislam) computes: the
path is turned and moved until it fits the one of VICON, with its size as it is. The
other two columns are those that its
[paper](http://www.cad.zju.edu.cn/home/gfzhang/projects/vrih-vislam-benchmark.pdf)
publishes. In millimeters, the error of the place (APE) and the one between an image and
the next (RPE):

| | This engine | SenseSLAM | VINS-Mono |
| --- | --- | --- | --- |
| A0 | 57.1 / 2.30 | 59.0 / 2.53 | 63.4 / 3.51 |
| A1 | 16.1 / 0.50 | 55.1 / 2.88 | 80.7 / 3.47 |
| A2 | 25.3 / 0.86 | 36.4 / 1.56 | 74.8 / 8.61 |
| A3 | 20.4 / 0.83 | 17.8 / 0.78 | 20.0 / 1.23 |
| A4 | 7.4 / 0.34 | 15.6 / 0.93 | 18.7 / 1.09 |
| A5 | 12.4 / 0.93 | 34.8 / 1.95 | 42.5 / 2.96 |
| A6 | 17.4 / 0.51 | 20.5 / 0.57 | 26.2 / 1.17 |
| A7 | 7.1 / 0.33 | 10.8 / 0.83 | 18.2 / 1.47 |
| **Mean** | **20.4 / 0.83** | 31.2 / 1.50 | 43.1 / 2.94 |

It never got lost. For an idea of what the makers of phones offer, the
[paper of RD-VIO](https://arxiv.org/pdf/2310.15072) gives from 17 to 40 mm for ARCore and
from 16 to 43 mm for ARKit, measured in the same way but with other recordings: they
cannot be put in this table.

### Without what is not of the tracking

In these recordings the path of VICON has its own clock, that is off by something from
-2 to 121 ms, always the same within each. It is also turned by half a degree or so, and
taken from a point some 2 cm away from the one it says. That is most of the error of the
table above. Once those constants are found out, this is what is left. In millimeters:
usual (rms), median and worst.

| | First time in the room | The room is known | First time, in real time |
| --- | --- | --- | --- |
| A0 | 3.4 / 2.2 / 10 | 4.0 / 2.6 / 10 | 3.7 / 2.6 / 15 |
| A1 | 5.2 / 2.8 / 22 | 2.4 / 1.9 / 5 | 4.7 / 2.6 / 19 |
| A2 | 2.9 / 1.9 / 7 | 2.7 / 1.7 / 10 | 3.2 / 2.0 / 9 |
| A3 | 1.2 / 0.9 / 3 | 0.9 / 0.9 / 2 | 1.1 / 0.9 / 2 |
| A4 | 1.8 / 1.5 / 5 | 1.3 / 1.0 / 3 | 1.7 / 1.4 / 4 |
| A5 | 3.5 / 3.3 / 6 | 3.2 / 2.8 / 6 | 3.7 / 3.5 / 7 |
| A6 | 1.6 / 1.3 / 4 | 1.2 / 0.7 / 3 | 1.6 / 1.1 / 4 |
| A7 | 1.7 / 1.2 / 7 | 1.5 / 1.3 / 3 | 1.8 / 1.2 / 6 |
| **Mean** | **2.7 / 1.9 / 8** | **2.2 / 1.6 / 5** | **2.7 / 1.9 / 8** |

In real time (`--live 1`) each image took from 2 to 4 ms, and none of 15 337 was left out.

### When it is made hard

The B series is a phone with other sensors, used on purpose in ways that are hard. `R` is
what the paper uses to say how well that is stood: less is better, and it counts how long
the phone was lost, how badly it was found and how far off it was.

| | What is done | APE | usual / median / worst | R | Best R of the paper |
| --- | --- | --- | --- | --- | --- |
| B0 | Turning fast | 12.7 | 10.5 / 6.9 / 61 | 0.063 | 0.306 (SenseSLAM) |
| B1 | Moving fast | 15.6 | 11.8 / 7.7 / 38 | 0.078 | 0.199 (SenseSLAM) |
| B2 | Shaking hard | 23.8 | 19.4 / 5.5 / 126 | 0.372 | 0.294 (ORB-SLAM2) |
| B3 | People moving | 29.0 | 11.9 / 7.5 / 36 | 0.145 | 0.465 (SenseSLAM) |
| B4 | Covering the camera | 10.1 | 7.1 / 5.1 / 27 | 0.051 | 0.326 (SenseSLAM) |
| B5 | Dark for 1 s at a time | 5.7 | 4.0 / 3.1 / 13 | | |
| B6 | Dark for 2 s at a time | 8.8 | 5.1 / 3.2 / 28 | | |
| B7 | Dark for 3 s at a time | 12.0 | 8.5 / 3.2 / 53 | | |

In the recordings with the light going out it was never off by more than 13, 28 and 53 mm,
dark moments included. While it is shaken hard it does worse than the best of the paper: it
was lost seven times, for 8.5 % of the time in all.

Two of them depend on luck more than the others: with six more draws of it (`--dice`, and
told for how long the light came in, as a phone does) the usual error went from 9 to 13 mm
in B0, and from 23 to 45 mm in B2.

### On a phone

Following an image, on one of the middle cores of a phone of 2020 (Snapdragon 865) and with a
map that was learned before, takes 3.5 ms in A7 and 3.8 ms in B2: half of the images less than
that, and 95 % of them less than 4.4 and 9.7. Looking for the place in the whole map takes some
tenths of a second, and is done in another thread. That is the engine alone, with the
recordings: how far off it is inside of the app was not measured yet.

### The room another day

What the app does each time it is opened: here a recording is gone through with the map
that another one left (`--with`). Between the two, things were moved, and some of them
were not there. In millimeters, where the camera is:

| Map of | Used in | It knew where it was after | usual / median / worst |
| --- | --- | --- | --- |
| A0 | A2 | 0.0 s | 5.3 / 4.2 / 14 |
| A2 | A0 | 0.0 s | 3.6 / 2.5 / 11 |
| A1 | A4 | 0.3 s | 2.4 / 1.7 / 8 |
| A4 | A1 | 0.3 s | 2.8 / 2.4 / 7 |
| A5 | A7 | 0.0 s | 1.8 / 1.7 / 4 |
| A6 | A5 | 0.2 s | 1.3 / 1.0 / 12 |
| A3 | A5 | 12.7 s | 3.1 / 2.8 / 6 |
| A7 | A5 | 37.7 s | 2.1 / 0.8 / 26 |
| B1 | B0 | 0.1 s | 7.6 / 3.4 / 62 |
| B1 | B2 | 0.1 s | 8.0 / 3.9 / 62 |
| B1 | B3 | 0.1 s | 9.2 / 7.9 / 23 |
| B1 | B4 | 0.1 s | 4.7 / 4.1 / 11 |
| B5 | B6 | 0.1 s | 3.6 / 2.2 / 22 |
| B5 | B7 | 0.1 s | 6.8 / 2.6 / 46 |

The two that took long begin looking at what the map does not have: with A3 there is
little more in common than the floor, and with A7 nothing until a cloth comes into sight.
In B2, where the phone is shaken, it said that it was lost for 12 % of the time.

One image alone is often enough. With the map of B1 and one image of every ten, each one
without the others (`--alone 10`), the place was found in 89 % of those of B0, 90 % of B2,
83 % of B3 and 64 % of B4; most of the others are blurred, have a hand in front, or show a
part of the room that the map hardly has. In up to 2 % it was another place, and that is
why it is looked at again before it is believed. In nine recordings that look at other
things, with the maps of A1 and B1, it never took them for known.

### How much of the room to learn

Once a map is finished it does not change: what was not seen is learned later, hanging from
its edge, and nothing makes it agree with the rest. Ten recordings in which the phone turns
all the way around (A0, A2, A6, and B0 to B7 without B2) were gone through with two maps of
each: one finished when it had turned 137 degrees, and the other at 330. With two draws of
luck, the usual error, without what is not of the tracking, goes from 6.9 to 5.2 mm, and is
less in 18 of the 20; the worst, from 36 to 23 mm; and the size of the room is off by 0.8 %
instead of 1.2 %. The second map also had more time. Going on to 400 degrees made no clear
difference. That is why the app asks for a whole turn.

### Which camera of the phone

Many phones have another back camera that sees much more, with less light and fewer pixels
for each degree. Both were compared with the same path and the same moments: three rooms of
[TUM VI](https://cvg.cit.tum.de/data/datasets/visual-inertial-dataset)
([paper](https://arxiv.org/abs/1804.06120), CC BY 4.0), whose fisheye was turned into what
the two cameras of a Galaxy S20 FE would have seen, of 67 and 104 degrees. The room is
learned in the first quarter and that map is used in the whole. In millimeters, APE, with two
draws of luck:

| | 67 degrees | 104 degrees |
| --- | --- | --- |
| Room 1 | 5.7, 5.4 | 4.7, 4.5 |
| Room 4 | 9.8, 6.1 | 5.2, 5.6 |
| Room 6 | 6.7, 6.3 | 6.4, 4.7 |
| **Mean** | **6.7** | **5.2** |
| Room 4, with the noise of little light | 29.0 | 8.1 |
| Room 6, with the noise of little light | 6.5 | 5.1 |

The wide one is better at the worst moments; at the usual ones there is no clear winner. The
noise was drawn: twice as much for the wide one, that gets a quarter of the light for each
pixel. A lens that bends the image does no harm, even if the engine is not told: with 8 %
at the sides, and with the 10 % that this phone says of its own, the error was from 4.6 to
5.9 mm in rooms 1 and 6. None of this was measured with the cameras of a real phone.

## What it does not do

- **Seeing nothing.** With the lens covered, in the dark or in front of a plain wall
  only the sensors are left: a few centimeters off after two or three seconds, and
  lost after that. It finds itself again as soon as it sees something known.
- **Shaking.** While the phone is shaken as hard as a hand can (measured with turns of 10
  to 19 radians a second and pushes of 4 to 8 times gravity) the images show nothing, and
  it is as if they were not there.
- **Rooms that change.** Furniture that moved is learned as new. If most of the room
  changed, or the light is very different, it may not be recognized, and then it has to be
  learned again.
- **Far from what it learned** the errors add up, as in any map that is made on the go.
  Whoever is going to use the whole room should show it the whole room.
- **One camera at a time**, with its focus as still as the phone allows.

## Ideas it is built on

All of it was written for this project. These are the works whose ideas it follows:

- Adding up the sensors between two moments, and correcting it later:
  [On-Manifold Preintegration for Real-Time Visual-Inertial Odometry](https://arxiv.org/abs/1512.02363).
- Moving a square until the light matches:
  [Lucas-Kanade 20 Years On](https://www.ri.cmu.edu/publications/lucas-kanade-20-years-on-a-unifying-framework/).
- Points as a distance along the ray of a pixel of the image they were found in, and
  matching light instead of corners:
  [Direct Sparse Odometry](https://arxiv.org/abs/1607.02565).
- Telling apart what moves on its own, and holding with the sensors alone, on a phone:
  [RD-VIO](https://arxiv.org/abs/2310.15072), in
  [XRSLAM](https://github.com/openxrlab/xrslam).
- How a whole engine of this kind is put together:
  [OKVIS2](https://arxiv.org/abs/2202.09199) and
  [Basalt](https://github.com/VladyslavUsenko/basalt-mirror).

No code was taken from them, nor from any engine under the GPL.
