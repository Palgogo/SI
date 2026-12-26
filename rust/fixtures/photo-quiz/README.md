# A playable photo quiz for visual comparison (Russian)

An original 15-question mini-round, not the third-party Visualka-14 pack.
The NASA photographs are used for educational/testing purposes and resized for
repository size. No music, audio or video is included.
* moon.jpg — NASA AS11-40-5903, https://eol.jsc.nasa.gov/SearchPhotos/photo.pl?frame=5903&mission=AS11&roll=40
* earthrise.jpg — NASA AS08-14-2383, https://eol.jsc.nasa.gov/SearchPhotos/photo.pl?frame=2383&mission=AS08&roll=14
* saturn.jpg — NASA/JPL-Caltech/Space Science Institute, PIA17172, https://science.nasa.gov/resource/the-day-the-earth-smiled/
NASA usage guidelines: https://www.nasa.gov/nasa-brand-center/images-and-media/
The questions are original. No NASA endorsement is implied.

Build: `python3 rust/fixtures/photo-quiz/build.py /tmp/photo-quiz.siq`.
The two real host binaries open the same generated SIQ in the visual workflow.
