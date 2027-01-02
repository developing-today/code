// Input forms for tools that otherwise wait for a typed command.
//
// Each tool lists its jobs, one line each: a name, then the command it sends.
//   {Label|42.50}         a field with its starting value
//   {Label?|}             a field that may be left empty
//   {Label|=a b c}        a choice; `a:Shown` gives it a nicer name, _ is a space, \_ is _
//   {Label*|text}         a large text box
//   {Label**|text}        a large text box that sends its command once per line
//   ¶                     starts the next command, for jobs that take several
// The tools read these commands already, so a form adds no rules of its own.
const colours = "=black brown red orange yellow green blue violet grey white";
const tones = "=C C# D Eb E F F# G Ab A Bb B";
const activity = "=moderate sedentary light active athlete";

export const tools = {
  "aquarium-stocking": ["Water change: change {Tank, litres|75} {Nitrate now, ppm|40} {Nitrate wanted, ppm|20}", "With tap nitrate: mix {Tank, litres|75} {Nitrate now, ppm|40} {Nitrate wanted, ppm|20} {In tap water, ppm|5}", "Repeated changes: series {Tank, litres|75} {Nitrate now, ppm|40} {Water changed, %|25} {How many changes|4}", "How many fish: stock {Tank, litres|75} {Total fish length, cm|30}"],
  "base-encoding-inspect": ["Encode: encode {Text*|Hello}", "Decode: {From|=hex base32 base58 base64 base64url} {Encoded text*|48656c6c6f}", "What is this?: detect {Encoded text*|SGVsbG8=}"],
  "battery-pack-calc": ["Pack: pack {Cell volts|3.7} {Cell amp-hours|3.0} {In series|4} {In parallel|2} {Discharge rate, C?|}"],
  "bill-split": ["Split a bill: split {Bill|42.50} {People|3} {Tip, %|18}"],
  "body-metrics-calc": ["BMI: bmi {Weight, kg|70} {Height, cm|175}", "Resting energy: bmr {Sex|=m:Male f:Female} {Weight, kg|70} {Height, cm|175} {Age|35}", `Daily energy: tdee {Sex|=m:Male f:Female} {Weight, kg|70} {Height, cm|175} {Age|35} {Activity|${activity}}`],
  bookmarks: ["Save a link: add {Address|https://example.com/} {Title?|}", "Find: find {Words|example}", "Tag: tag {Bookmark number|1} {Tags|reading}", "Note: note {Bookmark number|1} {Note|Read this weekend}", "Open: open {Bookmark number|1}", "Remove: remove {Bookmark number|1}"],
  "btu-sizing": ["Room: room {Length, m|5} {Width, m|4} {Height, m|2.6}", "Insulation: insulation {Insulation|=good standard poor}", "Temperature: delta {Difference from outside, °C|25}", "Windows: windows {Window area, m²|3.5}"],
  "cal-personal": ["Add an event: add {Day|2026-12-15} {Time|09:00} {Minutes|30} {Title|Planning}", "All day: allday {First day|2026-12-15} {Days|1} {Title|Holiday}", "Month: month {Month|2026-12}", "Agenda: agenda {From|2026-12-15} {Days|7}"],
  "calc-basic": ["Calculate: {Sum|0.1 + 0.2}", "Round: round {Decimal places|=2 0 1 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18} {Rounding mode|=half-even:Half_even half-up:Half_up floor:Floor ceiling:Ceiling} {Expression|1.005}"],
  "calc-graph": ["Plot: plot {Function of x|x^2 - 2}", "Window: view {x from|-5} {x to|5} {y from|-5} {y to|10}"],
  "calc-prog": ["Load: set {Number, such as 255, 0xff or 0b11|0xff}", "Combine: {With|=and or xor add sub mul} {Number|0x0f}", "Shift: {Direction|=shl:Left shr:Right rol:Rotate_left ror:Rotate_right} {Bits|1}", "Width: width {Bits|=32 8 16 64}"],
  "calc-sci-rpn": ["Calculate: eval {Expression|sqrt(2) * 3}", "Stack: {Numbers and operations|0.1 0.2 +}"],
  "calc-units-fx": ["Convert: {Amount and unit|1 mi} to {Into|km}", "Exchange rate: rate {Currency|USD} {Units for one euro|1.17}"],
  "capacitor-code": ["Capacitor: cap {Code printed on it|104K}", "Inductor: ind {Code printed on it|101K}"],
  "case-slug-convert": ["Convert: convert {Text*|Hello, World App!}", "Short slug: preview {Longest, letters|20} {Text|A fairly long page title}", "Join words: join {With|=- _ . /} {Text|Hello World App}"],
  "chmod-bitmask": ["Mode: mode {Number|750}", "Letters: symbolic {Permissions|rwxr-x---}", "Umask: umask {Mask|022} {Asked for|666}", "Change: delta {Mode|644} {Change|u+x}"],
  "chord-scale-finder": [`Chord: chord {Root|${tones}}{Kind|=:Major m:Minor 7:Seventh maj7:Major_7 m7:Minor_7 dim:Diminished aug:Augmented sus4:Sus_4}`, `Scale: scale {Root|${tones}} {Mode|=major minor dorian phrygian lydian mixolydian harmonic_minor}`],
  "coffee-brew-ratio": ["Brew: brew {Coffee, grams|30} {Water for each gram|15}"],
  "color-contrast-palette": ["Contrast: contrast {Text colour#|#777777} {Background#|#ffffff}", "Palette: palette {Colour#|#3366cc}", "Convert: convert {Colour, such as #3366cc or rgb(51,102,204)|#3366cc}"],
  "compost-ratio": ["Mix: mix {First material|=grass coffee food manure} {Parts|2} {Second material|=leaves straw cardboard sawdust} {Its parts|1}", "Scale: scale {Total parts|12}"],
  "compound-growth": ["Growth: grow {Starting balance|10000} {Yearly rate, %|7} {Years|10} {Added each year?|}"],
  "concrete-gravel-calc": ["Slab: slab {Length, m|4} {Width, m|3} {Depth, mm|100} {Bag yield, litres?|20}", "Footing: footing {Length, m|12} {Width, mm|400} {Depth, mm|300} {Bag yield, litres?|20}", "Post holes: post {Across, mm|300} {Depth, mm|600} {Holes|6} {Bag yield, litres?|10}", "Gravel: gravel {Area, m²|20} {Depth, mm|75} {Density, kg/m³?|1600}"],
  contacts: ["Add: add {Their key|abcdefgh12345678} {Your name for them|sky}", "Find: find {Name or detail|sky}", "Details: {Set|=email phone note} {Contact|sky} {To|sky@example.com}", "Rename: rename {Contact|sky} {New name|skye}", "Remove: remove {Contact|sky}"],
  "cron-explain": ["Explain: cron {Schedule|0 9 * * 1-5}", "systemd timer: timer {OnCalendar|Mon..Fri 09:00}", "Runs after: from {UTC time|2026-12-11T10:00}", "Time zone: tz {Offset|+01:00}"],
  "data-schema-format": ["Read: {Format|=json toml kdl} {Document*|{\"a\":1,\"b\":[true,false]}}", "Convert: to {Into|=toml json kdl}"],
  "date-business-days": ["Between: between {From|2026-12-01} {To, not counted|2026-12-15}", "Add or subtract: {Do|=add subtract} {Date|2026-12-11} {Days|5} {Count|=business:Working_days :Every_day}", "Holiday: {Do|=holiday:Add unholiday:Remove} {Date|2026-12-25}"],
  decks: ["Go to slide: goto {Slide, from 0|1}", "New deck: load {Slides in Markdown, split by ---*|# Hello\n---\n## Second slide}"],
  "dice-notation-lab": ["Odds: dice {Dice|4d6kh3}", "Roll: roll {Dice|2d20+5}"],
  "diff-patch-view": ["Show a diff: paste¶{Unified diff**|--- a.txt\n+++ b.txt\n@@ -1,2 +1,2 @@\n hello\n-old line\n+new line}¶end"],
  "dipole-antenna": ["Aerial: {Kind|=dipole:Dipole vertical:Quarter-wave_vertical folded:Folded_dipole} f={Frequency, MHz|146}MHz vf={Velocity factor|0.95}", "Wavelength: wave f={Frequency, MHz|146}MHz"],
  "docs-viewer": ["Search: search {Words|id}", "Page: page {Number|2}"],
  "drive-time": ["Arrival: drive {Leave at|22:15} {Miles|180} {Average mph|60} {Stops, minutes|30}"],
  "env-config-audit": ["Paste a .env: add {Lines**|PORT=8080\nDEBUG=false}", "Set: set {Name|PORT} {Value|9090}", "Environment: env {Name|staging}", "Compare: diff {First|default} {Second|staging}"],
  "epoch-time-convert": ["From epoch: {Unit|=epoch:Seconds millis:Milliseconds} {Number|1766560000}", "From a date: iso {Date and time|2026-12-24T06:30:00-06:00}", "Time zone: zone {Offset|-06:00}", "Duration: duration {Seconds, or 1d 2h 3m 4s|90061}"],
  "ev-charging-planner": ["Charge: charge {Battery, kWh|60} {From, %|20} {To, %|80} {Charger, kW|7.4} {Price, cents per kWh|30} {Range, km per kWh|5}"],
  "fence-post-calc": ["Fence: posts {Length, m|12} {Longest gap, m|1.8}", "Railing: balusters {Length, mm|2000} {Baluster width, mm|90}"],
  "file-drop-share": ["Share text: text {File name|note.txt} {Text*|Meet at noon}", "Share a file: drop {File name|photo.jpg} {Size|64KB} {For how long|1h} {Downloads allowed|5}"],
  "file-explorer": ["Filter by tag: filter {Tag|docs}"],
  "floor-pack": ["Boxes: floor {Length, ft|15} {Width, ft|12} {Sq ft in a box|20} {Price of a box|36.50} {Spare, %|10}"],
  "focus-blocks": ["Plan: focus {Start|09:00} {Work, minutes|25} {Break, minutes|5} {Blocks|4}"],
  "frame-mitre-calc": ["Frame: frame {Picture width, cm|30} {Picture height, cm|40} {Frame width, cm|3} {Mat border, cm|5}"],
  "gear-pulley-ratio": ["Gears: gear {Driving teeth|12} {Driven teeth|36} {Input RPM|900}", "Pulleys: pulley {Driving, mm|100} {Driven, mm|300} {Input RPM|1500} {Between centres, mm?|500}"],
  "gemini-viewer": ["Open: open {Address|gemini://example.org/}", "Follow a link: follow {Link number|1}"],
  "gopher-viewer": ["Open: open {Place|/doc/1}", "Search: search {Words|gopher}"],
  "grade-gpa-calc": ["Final exam: needed {Grade so far, %|82} {Final is worth, %|40} {Grade wanted, %|90}", "GPA: gpa {Grades and credits|A 3 B 4 B+ 3}", "With earlier terms: cumul {GPA so far|3.50} {Credits so far|60} {New grades and credits|A 3 B+ 3}", "Reach a GPA: target {GPA so far|3.20} {Credits so far|60} {Credits this term|15} {GPA wanted|3.30}"],
  "hash-checksum": ["Hash: {Kind|=hash:All_five sha256 blake3 sha1 md5 crc32} {Text*|hello}", "Check: verify {Expected|3610a686} {Text*|hello}", "HMAC-SHA256: hmac {Key|secret} {Message|hello}"],
  "html-viewer": ["Open: open {Page|/sample}", "Clean up HTML: sanitize {HTML*|<b>Hi</b><script>bad()</script>}"],
  "http-request-craft": ["Request: method {Method|=GET POST PUT PATCH DELETE HEAD OPTIONS}¶url {Address|https://example.com/api}", "Query: param {Name|q} {Value|hello world}", "Header: header {Name|Accept} {Value|application/json}", "Body: body {Text*|{\"name\":\"Ana\"}}"],
  "http-status-ref": ["Status: status {Code|404}", "Class: codes {Class|=4xx 1xx 2xx 3xx 5xx}", "Header: header {Name|Cache-Control}"],
  "jwt-inspect": ["Decode: decode {Token*|eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0IiwibmFtZSI6IkFuYSJ9.c2ln}"],
  "laundry-symbols": ["Label: decode {Wash|=wash40 wash30 wash60 handwash nowash} {Bleach|=nobleach bleach} {Dry|=tumblelow tumble notumble} {Iron|=ironlow iron ironhigh noiron}"],
  "loan-debt-amortizer": ["Loan: loan {Amount|1000} {Yearly rate, %|12}% {Months|12}", "Add a debt: debt {Name|card} {Balance|5000} {Yearly rate, %|24.99}% {Smallest payment|150}", "Pay off debts: budget {Each month|600}¶debts"],
  "log-trace-slicer": ["Paste logs: add {Lines**|ts=1000 level=error service=api status=500 msg=\"timed out\"\nts=1010 level=info service=api status=200 msg=\"ok\"}", "Level: filter level {Level|=error trace debug info warn fatal}", "Contains: filter grep {Text|timed out}"],
  "lora-link-budget": ["Link: link {Power, dBm|14} {Sending antenna, dBi|2} {Receiving antenna, dBi|2} {Sensitivity, dBm|-137} {Frequency, MHz|915}", "Distance: distance {Kilometres|10}", "Losses: loss {Cables, dB|2}¶fade {Safety margin, dB|10}"],
  "lumber-boardfoot": ["Boards: board {Thickness, in|2} {Width, in|6} {Length, ft|8} {How many|10} {Price per board foot|4.50}", "Deck: deck {Length, m|4} {Width, m|3} {Board width, mm|140} {Gap, mm|5}"],
  "markdown-table-pivot": ["Paste a table: row {Rows, first one is the header**|region,sales\nNorth,100\nSouth,250\nNorth,50}", "Summarise: pivot {Group by|region} {Column|sales} {With|=sum count min max}", "Sort: sort {Column|region} {Order|=:A_to_Z desc:Z_to_A}"],
  "metronome-tap-tempo": ["Tempo: bpm {Beats a minute|92.5}", "Time signature: sig {Beats and note|=3/4 4/4 6/8 2/4 5/4 7/8}", "List beats: beats {How many|12}"],
  "mind-map": ["Add: add {Short id|trip} {Under|R} {Name|Plan a trip}", "Link: link {From|Q} {To|R}", "Rename: rename {Id|Q} {Name|Big projects}"],
  "mortgage-refinance": ["Compare: refi {Balance|300000} {Rate now, %|7} {New rate, %|6} {Closing costs|6000} {Years left|30} {New term, years|30}"],
  "moving-load-estimator": ["Add: add {Room|bedroom} {Item|=medium small large wardrobe-box bed sofa table} {How many|6}", "Remove: remove {Room|bedroom} {Item|=medium small large wardrobe-box bed sofa table} {How many|1}", "Units: units {Show|=ft:Cubic_feet m:Cubic_metres}"],
  "notes-wall": ["Add a note: add {Note*|Pick up a library book}"],
  "ohms-led-divider": ["Ohm's law: ohm v={Volts|12} r={Ohms, such as 220 or 4.7k|220}", "LED resistor: led supply={Supply, volts|5} vf={LED drop, volts|2} i={Current, mA|20}mA count={LEDs in a row|1}", "Voltage divider: divider vin={Volts in|9} r1={Top resistor|10k} r2={Bottom resistor|10k}"],
  "paint-plan": ["Cans: paint {Wall area, sq ft|420} {Coats|2} {A can covers, sq ft|350} {Spare, %|10}"],
  "paper-size-ref": ["Paper: paper {Size|=A4 A0 A1 A2 A3 A5 A6 B4 B5 Letter Legal Tabloid}", "Photo print: photo {Inches|=4x6 5x7 8x10}", "Ring: ring {US size|7}"],
  "password-entropy": ["Check: check {Password to check|correct horse battery}", "Estimate: estimate {Length|12} {Letters used|=all lower upper digits symbols}", "Make a passphrase: phrase {Words|5}"],
  "paycheck-estimator": ["Salary: salary {A year|80000} {Paid|=biweekly weekly semimonthly monthly}", "Hourly: hourly {An hour|25} {Hours a week|40} {Paid|=biweekly weekly semimonthly monthly}", "Withhold: withhold {Name|federal} {Rate, %|12}"],
  "pet-feeding-calc": ["Food: feed {Weight, kg|10} {Food, kcal per 100 g|350} {Meals a day|2}", "Dose by weight: dose {Weight, kg|10} {mg for each kg|5}"],
  poll: ["Question: ask {Question|When should we meet?}", "Add a choice: option {Choice|Friday at noon}", "Vote: vote {Choice numbers|1}", "Counting: method {Count|=approval:Any_you_like plurality:One_vote_each ranked:Ranked}"],
  "pool-chemistry": ["Chlorine: dose {Pool, litres|50000} {Now, tenths of a ppm|10} {Wanted, tenths of a ppm|30}"],
  "power-cost": ["Cost: power {Watts|1500} {Hours a day|4} {Days|30} {Price, cents per kWh|16.5}"],
  "print-fit": ["Print: print {Picture width, pixels|3600} {Picture height, pixels|2400} {Paper width, in|10} {Paper height, in|8}"],
  "pwm-frequency": ["PWM: pwm {Frequency|1kHz} {Duty, %|25} {Supply, volts?|5}", "Pulse: period {Repeats every|20ms} {High for|1.5ms}", "Timer: timer {Clock|16MHz} {Frequency|3kHz} {Bits|=8 16}"],
  qotd: ["Add a quote: submit {Who|Ana} | {Quote|Start where you are.}", "Day: date {Date|2026-12-24}"],
  qr: ["Make a code: encode {Text or address*|https://example.com/}"],
  "race-pace-splits": ["Pace: pace {Finish time|50:00} {Distance, km|10}", "Predict: predict {Finish time|50:00} {For, km|10} {Next race, km|20}"],
  "rain-harvest-calc": ["Yield: yield {Roof, m²|100} {Rain, mm|25} {Caught, %|85}", "Tank size: size {Used a day, litres|150} {Dry days|21}", "First flush: flush {Roof, m²|100}"],
  "reading-pace": ["Plan: read {Pages in the book|320} {Pages read|72} {Days left|14} {Pages an hour|30}"],
  "recipe-scaler": ["Scale: scale {Recipe serves|4} {You need|6} {Amount|1.5} {Unit and ingredient|cups flour}", "Servings: servings {Recipe serves|4} {You need|8}"],
  "regex-glob-test": ["Regex: match {Pattern, no spaces|[a-z]+@[a-z.]+} {Text*|write to ana@example.com today}", "File pattern: glob {Pattern|*.md} {Name|readme.md}", "Explain: explain {Pattern|^\\d{3}-\\d{4}$}"],
  "rent-affordability": ["Rent: rent {Yearly income|60000} {Rent at most, % of income|30} {Deposit, months|1} {Fees|200} {Saved each month|400}"],
  "resistor-code": [`4 bands: bands4 {First|${colours.replace("=", "=yellow violet ").replace(" yellow green", " green").replace("blue violet", "blue")}} {Second|${colours.replace("=", "=violet ").replace("blue violet", "blue")}} {Multiplier|=red black brown orange yellow green blue violet gold silver} {Tolerance|=gold silver brown red green blue violet grey}`, "Value to colours: encode {Ohms|4700}", "Chip marking: smd {Marking|473}"],
  "roof-pitch-calc": ["Pitch: pitch {Rise|6} {Run|12}", "Rafter: rafter {Rise|6} {Run|12} {Overhang|2}", "Area: area {Slope length|15.65} {Building length|10} {Waste, %|10}"],
  "sale-price": ["Price: sale {Price|80} {Discount, %|25} {Sales tax, %|5.5}"],
  "savings-goal": ["Plan: plan {Goal|500} {Saved so far|125} {Weeks left|8}"],
  "screen-dpi-aspect": ["Screen: screen {Width, pixels|1920} {Height, pixels|1080} {Diagonal, in|24} {Scaling, %|50}"],
  "seed-germination-planner": ["Plan: plan {Last frost|2026-04-15} {Start indoors, weeks before|8} {Days to sprout|7} {Days to harvest|65} {Seeds|50} {Seeds that sprout, %|85} {Seed age, years|2}"],
  "semver-range": ["Check: check {Range|^1.2.3} -- {Versions|1.2.3 1.9.0 2.0.0}"],
  "serial-baud-timing": ["Timing: uart {Baud rate|=9600 1200 2400 4800 19200 38400 57600 115200} {Data bits|=8 7 5 6} {Parity|=n:None e:Even o:Odd} {Stop bits|=1 2} {Clock, Hz?|16000000}"],
  "shift-hours": ["Hours: shift {Start|22:30} {End|06:15} {Unpaid, minutes|30} {Shifts|4}"],
  "shoe-size-convert": ["Shoes: shoe {For|=women men} {US size|8}", "Clothing: clothing {Letter|=M S L XL XXL}"],
  sketch: ["Rectangle: rect {Name|box} {X position|20} {Y position|30}", "Copy: copy {New name|copy1} {Of|box}"],
  "solar-tilt-planner": ["Panel: plan {Latitude, °|40} {Degrees east of your time-zone meridian|5}"],
  "sourdough-hydration": ["Dough: dough {Flour, g|500} {Water, g|350} {Starter, g|100} {Starter hydration, %|100} {Dough wanted, g|1000}"],
  "stair-stringer": ["Stairs: calc {Total rise, mm|2600} {Steps|13} {Going, mm|250}"],
  "sticky-didit": ["Add a sticky: note {Short id|home} {Note|Water the plants}"],
  "stitch-row-counter": ["Gauge: gauge {Stitches|20} {Rows|28} {Swatch, mm|100} {Panel width, mm|500} {Panel height, mm|600}", "Repeat: counter {Rows in a repeat|8}"],
  "subnet-cidr": ["Network: cidr {Address and prefix|192.168.1.0/26}", "Split: split {Network|192.168.1.0/24} {New prefix|26}", "Hosts: hosts {Devices|500}", "Mask: mask {Mask or prefix|255.255.255.192}", "Combine: aggregate {Networks|10.0.0.0/24 10.0.1.0/24}"],
  "text-counter": ["Count: count {Text*|Paste your text here. It counts words, letters and sentences.}"],
  "tile-grout-calc": ["Tiles: tile {Length, m|3} {Width, m|4} {Tile size, cm|30} {Waste, %|10} {Joint width, mm|3} {Joint depth, mm|10} {Tiles in a box|12}"],
  timers: ["Start: start {Name|tea} {For|4m}", "Pomodoro: pomodoro {Work, minutes|25} {Break|5} {Long break|15} {Long break every|4}", "Pause or resume: {Do|=pause resume cancel} {Name|tea}"],
  "trip-cost": ["Trip: trip {Miles|300} {Miles per gallon|30} {Fuel price|3.5} {Travellers|2}"],
  "tyre-size-compare": ["Compare: compare {Width|225} {Profile|65} {Rim|17} {New width|235} {New profile|60} {New rim|17} {Speed, km/h|100}"],
  "unit-price": ["Compare: compare {First price|3.75} {First size|12} {Second price|6.50} {Second size|24}"],
  "ups-runtime": ["Runtime: runtime {Battery, watt-hours|1000} {Load, watts|200} {Efficiency, %|85} {Usable charge, %|80}"],
  "url-codec": ["Encode or decode: {Do|=encode decode encode-form decode-form} {Text*|a b&c}", "Take apart: parse {Address*|https://example.com/search?q=hello&page=2}"],
  "uuid-ulid-inspect": ["Inspect: inspect {UUID or ULID|01AN4Z07BY79KA1307SR9X4MV3}"],
  "wallpaper-rolls": ["Rolls: roll {All walls, m|14} {Wall height, m|2.4} {Roll width, m|0.53} {Roll length, m|10.05} {Pattern repeat, m|0.53} {Doors and windows, m²|1.5}"],
  whiteboard: ["Note: note {Across|40} {Down|40} {Colour|=yellow blue green pink} {Text|Book the hall}", "Frame: frame {Across|10} {Down|10} {Width|300} {Height|200} {Title|To do}", "Edit: edit {Number|1.1} {Text|Book the big hall}", "Delete: delete {Number|1.1}"],
  "wireguard-planner": ["Network: subnet {Tunnel network|10.6.0.0/24}", "Add a device: peer {Name|laptop} {Address?|}", "Allow: allow {Device|laptop} {Networks|10.6.0.0/24}", "Endpoint: endpoint {Device|laptop} {Host and port|vpn.example.com:51820}"],
  "forums": ["New board: board {Name|general}", "New topic: topic {Board|general} {Title|Welcome}", "Reply: reply {Topic id|1} {Text|Hello everyone}", "Hide post: hide {Topic id|1} {Post id|1}", "Theme: theme {Name|default}", "Action: {Do|=list challenge help}"],
  "issue-board": ["New issue: create {Title|Plan a trip}", "Move issue: move {Issue id|1} {Status|=backlog todo in\\_progress:In_progress review done}", "Action: {Do|=list help}"],
  "lounge": ["Action: {Do|=status play challenge example help}", "Save preset: preset save {Name|my-room}", "Export: export {Format|=json md csv graph}"],
  "microblog": ["Post: post {Text*|Hello world!}", "Reply: reply {Post id|p1} {Text|Nice post!}", "Quote: quote {Post id|p1} {Text|Worth reading}", "Petname: petname {DID|did:example:123} {Name|sky}", "Verify DID: verify {DID|did:example:123} {Handle|sky.example}", "Action: {Do|=timeline challenge help}"],
  "paste-vault": ["New paste: paste {Title|Shopping}¶{Text**|Milk\nEggs}¶.", "Find: find {Words|Milk}"],
  "photo-feed": ["New album: album {Title|Travel}", "Caption: caption {Photo text|Sunset over the ridge}", "Like: like {Post id|1}", "Comment: comment {Post id|1} {Text|Great shot!}", "Action: {Do|=list challenge help}"],
  "snippet-share": ["New snippet: clear¶line {Text**|let x = 1;\nprint(x);}¶paste"],
  "sprite-studio": ["Open sprite: open {Name|hero/scout}", "Paint pixel: dot {X|3} {Y|4} {Ink 0-32|17}", "Select ink: ink {Ink 0-32|17}", "Frame or edit: {Do|=list dupe flip play stop undo redo export}"],
  "vault": ["Save note: note {Name|inbox} {Body*|# Idea\nSee [[index]]}", "Open note: get {Name|inbox}", "Backlinks: backlinks {Name|index}", "Graph: graph {Export?|=:Summary export:Export_graph}", "Action: {Do|=list challenge help}"],
  "workspace-pages": ["New page: page {Title|Planning}", "Open page: open {Page id|p1}", "Add block: block {Page id|p1} {Kind|=text heading todo bullet} {Text|First task}", "Add row: row {Title|Spec} {Status|=open doing done} {Points|3}", "Filter rows: filter {Status|=open doing done}", "Action: {Do|=list challenge help}"],
  "yarn-yardage-scaler": ["Swap yarn: scale {Metres needed|1000} {Pattern weight|=worsted lace fingering sport dk aran bulky} {Your weight|=dk lace fingering sport worsted aran bulky} {Skein, m|150} {Skein, g|50}"],
  // Promoted from semantic-fallback.mjs + unadapted utilities (M10)
  "aurora-reach": [
    "Move: {Direction|=w:North s:South a:West d:East}",
    "Sail: sail {X, 0-4095|100} {Y, 0-4095|100}",
    "Voyage: {Action|=rescue reset}",
  ],
  "awg-wire-drop": [
    "Wire & run: wire {Gauge|12}¶run {One-way run, m or ft|15}¶current {Amps|10}¶volts {Volts|12}",
    "Wire size: wire {Gauge|12} {Metal|=copper aluminum}",
  ],
  battleship: [
    "Fire: fire {Square|A1}",
    "Auto place: auto {Seed|1}",
    "Place ship: place {Ship|=carrier battleship cruiser submarine destroyer} {Square|A1} {Direction|=h:Across v:Down}",
  ],
  bridge: [
    "Bid: bid {Call|1NT}",
    "Play card: play {Card|AS}",
    "View as: as {Seat|=s n e w spectator}",
    "New deal: new {Seed|1}",
    "Actions: {Action|=hint cpu next help}",
  ],
  "cal-shared": [
    "Add event: add {Event id|ev1} {Date|2026-12-15} {Time|09:00} {Minutes|30} {Title|Sync}",
    "Move event: move {Event id|ev1} {UTC date|2026-12-15} {UTC time|09:00} {Minutes|30}",
    "Repeat event: repeat {Event id|ev1} {Frequency|=daily weekly} {Occurrences|3} {Interval|1}",
    "Repeat in zone: repeat-wall {Event id|ev1} {Time zone|America/New_York} {Frequency|=daily weekly} {Occurrences|3} {Interval|1}",
    "Stop repeating: repeat {Event id|ev1} off",
    "Cancel instance: cancel-instance {Event id|ev1} {Original UTC date|2026-12-15} {Original UTC time|09:00}",
    "Clear instance change: clear-instance {Event id|ev1} {Original UTC date|2026-12-15} {Original UTC time|09:00}",
    "Move instance: move-instance {Event id|ev1} {Original UTC date|2026-12-15} {Original UTC time|09:00} {New UTC date|2026-12-16} {New UTC time|10:00} {Minutes|30}",
    "Window: range {From UTC date|2026-12-15} {Days|7}",
    "Write as: as {Writer|alice}",
    "View as: viewer {Viewer|alice}",
    "Access: grant {Viewer|bob} {Level|=freebusy details edit none}",
    "Sync replica: sync {From|alice} {To|bob}",
    "Commands: {Action|=syncall freebusy conflicts help}",
  ],
  checklist: [
    "Add item: add {Id|item1} {Text|Review checklist}",
    "Open list: list {Name|default}",
    "Check item: check {Id|item1}",
  ],
  codenames: [
    "Clue: clue {Word|river} {Count|2}",
    "Guess: guess {Square 1-25|1}",
    "View as: as {Role|=red-spymaster red-agent blue-spymaster blue-agent spectator}",
    "Actions: {Action|=end hint solo hotseat next reveal status codebook help}",
  ],
  "core-graph": [
    "Add object: object {Id|note1} {Body|Hello graph}",
    "Set parent: parent {Child|note1} {Parent|root}",
    "Commands: {Action|=help}",
  ],
  cribbage: [
    "Play card: play {Card|5H}",
    "Discard: discard {First card|7C} {Second card|8D}",
    "New game: new {Seed|1}",
  ],
  "default-view": [
    "Page: page {Page|1}",
    "Breakpoint: bp {Size|=xl lg md sm}",
    "Resize: resize {Width px|1440}",
    "Actions: {Action|=drawer step quit}",
  ],
  "fifteen-puzzle": [
    "Move: {Direction|=up down left right}",
    "Slide tile: move {Tile|15}",
    "New game: new {Seed|1}",
  ],
  freecell: [
    "Move: move {From pile|1} {To pile|2} {Count?|}",
    "Actions: {Action|=auto help}",
  ],
  futoshiki: [
    "Set digit: set {Row|1} {Col|1} {Digit|1}",
    "Clear cell: clear {Row|1} {Col|1}",
    "Actions: {Action|=hint check help}",
  ],
  "gin-rummy": [
    "Turn: {Action|=draw take pass help}",
    "Discard: discard {Card|5H}",
    "Knock: knock {Card|5H}",
  ],
  "graph-explorer": [
    "Zoom: zoom {Level|=2:2x 1:1x 3:3x 4:4x}",
    "Actions: {Action|=render back help}",
  ],
  hanabi: [
    "Give hint: hint {Seat|p2} {Clue|=red yellow green blue white 1 2 3 4 5}",
    "Seats: {Players|=seats_2:2_players seats_3:3_players seats_4:4_players seats_5:5_players}",
  ],
  hearts: [
    "Play card: play {Card|2C}",
    "Pass three: pass {First card|QS} {Second card|AS} {Third card|KS}",
    "New game: new {Seed|1}",
  ],
  holdem: [
    "Turn: {Action|=check call fold allin help}",
    "Bet: bet {Amount|20}",
    "Raise: raise {Total|40}",
  ],
  "image-viewer": [
    "Zoom: zoom {Mode|=+:Zoom_in -:Zoom_out reset:Reset_100%}",
  ],
  irc: [
    "Join channel: /join {Channel|#general}",
    "Say: /say {Message|Hello everyone}",
    "Nickname: /nick {Name|guest}",
  ],
  kakuro: [
    "Set digit: set {Row|1} {Col|1} {Digit|1}",
    "Clear cell: clear {Row|1} {Col|1}",
    "Actions: {Action|=hint check help}",
  ],
  "koi-koi": [
    "Play card: play {Card|1a} {Field card?|}",
    "Decision: {Action|=koikoi stop help}",
  ],
  launchpad: [
    "Workspace: {Action|=catalog presets history compare undo redo}",
  ],
  layout: [
    "Inspect: {Action|=presets sessions step}",
    "Page: page {Page index|0}",
  ],
  lending: [
    "Checkout: checkout {Item|DRILL-01} {Borrower|BORROWER-ALICE}",
    "Return: return {Item|DRILL-01} {Borrower|BORROWER-ALICE}",
    "Desk: {Action|=list reset}",
  ],
  "liars-dice": [
    "Bid: bid {Quantity|2} {Face|=4 1 2 3 5 6}",
    "Actions: {Action|=liar reset help}",
  ],
  mastermind: [
    "Guess: guess {Four colours (R O Y G B P)|R O Y G}",
    "New game: new {Seed|1}",
  ],
  masyu: [
    "Link edge: link {Row|1} {Col|1} {Direction|=right left up down}",
    "Actions: {Action|=check hint next reset help}",
  ],
  "media-viewer": [
    "Playback: {Action|=play pause mute unmute}",
    "Open stream: stream_open {Ceiling bytes?|}",
  ],
  "mexican-train": [
    "View table as: as {Seat|=p1 p2 p3 p4 spectator}",
  ],
  notebook: [
    "Add note cell: add_md {Id|cell1} {Markdown*|# Notes}",
    "Add code cell: add_code {Id|cell2} {Code*|1 + 2}",
    "Actions: {Action|=run help}",
  ],
  "oh-hell": [
    "Bid: bid {Tricks|2}",
    "Play card: play {Card|AS}",
    "Seats: seats {Players|=3 4 5}",
  ],
  "pentomino-tiling": [
    "Show piece: show {Piece|=F I L P N T U V W X Y Z}",
    "Place piece: place {Piece|=F I L P N T U V W X Y Z} {Orientation|0} {Row|0} {Col|0}",
    "Actions: {Action|=hint help}",
  ],
  pinochle: [
    "Bid: bid {Points|250}",
    "Trump: {Suit|=trump_spades:Spades trump_hearts:Hearts trump_diamonds:Diamonds trump_clubs:Clubs}",
    "Play card: play {Card|AS}",
  ],
  recommendations: [
    "Search: search {Query|notes}",
    "Recommend: add_rec {Object id|item1} {Reason|Useful}",
    "Actions: {Action|=feed policy help}",
  ],
  "rummy-500": [
    "Turn: {Action|=draw help}",
    "Take discard: take {Card|7H}",
    "Meld: meld {Cards|7H 7D 7C}",
  ],
  "set-daily": [
    "Find set: set {Three cards (A-L)|A B C}",
    "Actions: {Action|=hint new restart help}",
  ],
  sheets: [
    "Set cell: SET {Cell|A1} {Value or formula|42}",
    "Get cell: GET {Cell|A1}",
    "Sheet: {Action|=LIST EVAL CLEAR}",
  ],
  skat: [
    "Bid: bid {Value|18}",
    "Turn: {Action|=hold pass pickup help}",
    "Discard: discard {First card|7C} {Second card|8C}",
  ],
  spades: [
    "Bid: bid {Tricks|=3 1 2 4 5 6 7 8 9 10 11 12 13 nil}",
    "Play card: play {Card|2C}",
    "New game: new {Seed|1}",
  ],
  "spider-solitaire": [
    "Move: move {From pile|1} {To pile|2} {Count?|}",
    "Actions: {Action|=deal restart help}",
  ],
  "ssh-viewer": [
    "Connect: connect {Host|example.com} {Fingerprint|SHA256:demo}",
    "Commands: {Action|=help}",
  ],
  study: [
    "Add card: add {Front|What is 2+2?} | {Back|4}",
    "Review: {Action|=next show remember miss deck progress}",
  ],
  "telnet-viewer": [
    "Connect: connect {Host|example.com} {Port?|23}",
    "Commands: {Action|=help}",
  ],
};

/** Split one job line into its name, its commands and its fields. */
export function readJob(line) {
  const [, name, pattern] = /^([^:]+): ([\s\S]+)$/.exec(line), fields = [];
  // A field ends at the last brace before the next field, so its text may hold braces of its own.
  const commands = pattern.split("¶").map(part => {
    const pieces = [];
    let rest = part;
    while (rest) {
      const start = rest.search(/\{[^{}|]+\|/);
      if (start < 0) { pieces.push(rest); break; }
      if (start) pieces.push(rest.slice(0, start));
      let depth = 0, end = start;
      do { depth += rest[end] === "{" ? 1 : rest[end] === "}" ? -1 : 0; end++; } while (depth && end < rest.length);
      const [, label, mark, start_] = /^([\s\S]+?)(\*\*|[*?#]?)\|([\s\S]*)$/.exec(rest.slice(start + 1, end - 1));
      const options = start_.startsWith("=") ? start_.slice(1).split(" ").map(option => {
        const at = option.indexOf(":");
        const unesc = (text, space) => text.replaceAll("\\_", "\0").replaceAll("_", space).replaceAll("\0", "_");
        const value = unesc(at < 0 ? option : option.slice(0, at), option.length > 1 ? " " : "_");
        return { value, name: at < 0 ? value : unesc(option.slice(at + 1), " ") };
      }) : null;
      fields.push({ label, start: options ? options[0].value : start_, options, optional: mark === "?", colour: mark === "#", large: mark.startsWith("*"), lines: mark === "**" });
      pieces.push(fields.length - 1);
      rest = rest.slice(end);
    }
    return pieces;
  });
  return { name, commands, fields };
}

/** Safely coerce an arbitrary value to a string without throwing. */
export function safeText(value, fallback = "") {
  if (value === null || value === undefined || typeof value === "symbol") return fallback;
  try {
    return String(value);
  } catch {
    return fallback;
  }
}

/** The commands a filled-in job sends. */
export function jobCommands(job, values) {
  const fields = Array.isArray(job?.fields) ? job.fields : [];
  const commands = Array.isArray(job?.commands) ? job.commands : [];
  const vals = values === undefined
    ? fields.map(field => {
      try {
        return field?.start ?? "";
      } catch {
        return "";
      }
    })
    : (Array.isArray(values) ? values : []);
  const clean = i => {
    const field = fields[i];
    if (!field || typeof field !== "object") return "";
    let raw;
    try {
      raw = vals[i] ?? "";
    } catch {
      return "";
    }
    let large = false;
    try {
      large = Boolean(field.large);
    } catch {
      large = false;
    }
    return large ? safeText(raw).replaceAll("\r", "") : safeText(raw).trim();
  };
  return commands.flatMap(pieces => {
    if (!Array.isArray(pieces)) return [];
    const many = pieces.find(piece => {
      if (typeof piece !== "number" || !Number.isInteger(piece)) return false;
      try {
        return Boolean(fields[piece]?.lines);
      } catch {
        return false;
      }
    });
    const build = line => {
      const text = pieces
        .map(piece => (typeof piece !== "number" ? safeText(piece) : piece === many ? safeText(line) : clean(piece)))
        .join("");
      return many === undefined ? text.trim() : text;
    };
    return many === undefined ? [build()] : clean(many).split("\n").map(build);
  });
}
