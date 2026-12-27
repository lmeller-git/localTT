+++
name = "Gunslinger"
hit_die = "d10"
saves = ["dex", "cha"]
skills = { choose = 2, from = ["acrobatics", "perception", "sleight_of_hand", "stealth"] }

[spellcasting]
ability = "wis"
slots = "half"
spells = { 2 = 2, 3 = 3, 5 = 4 }

[features]
1 = ["Quick Draw"]
2 = ["Trick Shot"]
3 = ["Gun Order"]
4 = ["Ability Score Improvement"]
7 = ["Gun Order feature"]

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
