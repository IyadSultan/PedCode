GOAL:    a clinician or genetic counsellor sees a plain-text file become a correct NSGC pedigree that exports anywhere; remembers "one text file, the whole family".
OUTPUT:  HyperFrames 1920x1080, 30 fps, 30 s (900 frames). Music + 3 effects, no voice; on-screen captions.
LOOK:    ground #FFFFFF; ink #102A2E; accent teal #00838F only on: highlighted code token, reveal field, wordmark, terminal ground.
         code pane #F3F6F6, JetBrains Mono 20/28 px; captions Inter 600 44 px white on #102A2E bar, 8 px radius, bottom title-safe.
         display Inter 800, wordmark 170 px, -3% tracking. The drawing is the app's real SVG output (examples/hboc.pedc).
OBJECTS: the real hboc.pedc lines; the real pedcode SVG symbols (squares, circles, carrier shading, +/- marks, proband arrow); real CLI output.
MOTION:  enter power3.out 0.35 s; symbols back.out(2) scale 0.5->1; camera power3.inOut 0.6 s; line reveal = clip wipe 0.2-0.45 s.
SHOTS:   0-3.4 hook: typed lines I-1..I-4 drop symbols, camera 2.4x on gen I | 3.4-6.3 reveal: teal field wipe, "PedCode" |
         6.3-9.8 build gens II-IV + unions, camera to full | 10-12.4 punch II-3 dx | 12.6-15.2 punch III-1 variants | 15.4-17 pull back |
         17-19.5 payoff: code pane exits, full pedigree centred + legend | 19.5-25 terminal: check/pdf/fhir/ped real output |
         25-30 end card: claim, mark carried in, wordmark, CTA `pedcode-viewer hboc.pedc`.
BANNED:  dark void, glow, particles, gradients, glass cards, cream+serif, three cards, docked logo, everything fading up, invented UI.
QA:      frames 0, 1.2, 4.5, 8.5, 11, 13.5, 18.5, 23, 28.5.
