+++
name = "Gunslinger"
hit_die = "d10"
saves = ["dex", "cha"]
skills = { choose = 2, from = ["acrobatics", "perception", "sleight_of_hand", "stealth"] }
equipment = [
    ["crossbow, light + 20 bolts", "any simple weapon"],
    ["leather armor + 2 daggers"],
    ["explorer's pack", "dungeoneer's pack"],
]

[training]
armor = ["light armor"]
weapons = ["simple weapons", "firearms"]
tools = ["tinker's tools"]

[spellcasting]
ability = "wis"
slots = "half"
spells = { 2 = 2, 3 = 3, 5 = 4 }

[features]
1 = ["Quick Draw"]
2 = ["Trick Shot", "Shooting Stance"]
3 = ["Gun Order"]
4 = ["Ability Score Improvement"]
7 = ["Gun Order feature"]

[choices."Shooting Stance"]
count = { 2 = 1, 10 = 2 }
from = ["Hip Fire", { name = "Long Watch", level = 10, needs = "a rifle" }]

[multiclass]
requires = ["dex"]
weapons = ["firearms"]
+++

A wandering sharpshooter who works small magics into powder and lead.

### Quick Draw

You have a bonus to initiative equal to your proficiency bonus.

### Trick Shot

At 2nd level you learn to cast spells through your weapon. You regain your spell slots
when you finish a long rest.

### Shooting Stance

At 2nd level you choose a stance, and another one at 10th level.

#### Hip Fire

You can draw and shoot in the same moment.

#### Long Watch

While you do not move, your rifle has twice its range.
