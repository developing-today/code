# Concrete & Gravel Volume

Work out how much concrete a slab, a strip footing or a set of post holes needs, how many bags that is, and how much gravel covers an area. A 4 m by 3 m slab 100 mm deep holds 1.2 m³ of concrete, which is 60 bags if each bag makes 20 L.

| Command                 | What it does                                                                                                    |
| ----------------------- | --------------------------------------------------------------------------------------------------------------- |
| `slab 4 3 100 20`       | A slab's length and width in metres and its depth in millimetres, with the litres one bag makes.                |
| `footing 12 400 300 20` | A strip footing's length in metres and its width and depth in millimetres.                                      |
| `post 300 600 6 10`     | Round post holes: the diameter and depth in millimetres and the number of holes.                                |
| `gravel 20 75 1600`     | Gravel over an area in square metres at a depth in millimetres, with an optional density in kg per cubic metre. |

The bag size is optional. Without it you get the volume alone, because a bag's yield depends on the product: read the litres of mixed concrete it makes from its label. Gravel weight uses 1600 kg per cubic metre unless you give another figure; that is a common estimating figure for loose gravel, and your supplier's figure is better. The `example`, `help` and `reset` commands work across hosts.

Lengths and widths in metres take up to 3 decimals, from 0.001 to 999.999 m. Depths, footing widths and diameters are whole millimetres, depths up to 3000 mm and diameters up to 1000 mm. Post holes run from 1 to 500, bag yields from 0.1 to 1000 L, gravel areas from 0.01 to 100000 m² and densities from 500 to 5000 kg/m³.

All arithmetic uses whole numbers: volumes are worked in cubic millimetres and rounded once to the litre, bag counts round up so you never run short, and tonnes round to 0.01 t. Post holes are cylinders worked with π to six decimals. None of the figures include spare for spillage, spreading, uneven ground or settling, so order a little extra. It makes no network requests.
