# Aquarium Stocking & Water-Change Calculator

This first slice estimates the replacement-water volume needed for a nitrate reduction. For example, `change 75 40 20` means a 75 L tank at 40 ppm, targeting 20 ppm; with 0 ppm replacement water, the estimate is a 50% change (37.50 L).

The calculation assumes complete mixing and replacement water at 0 ppm nitrate. It is a calculation aid only, not veterinary advice or a husbandry recommendation. Check source-water readings and consult an aquatic veterinarian or qualified aquarist for animal-care decisions.

Enter `change <tank-liters> <current-ppm> <target-ppm>`. The command accepts tank volume to two decimal places and whole-number ppm values. `example` runs the worked example; `reset` clears the result.
