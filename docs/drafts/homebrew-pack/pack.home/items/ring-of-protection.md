+++
name = "Ring of Protection"
replaces = "srd2014:item/ring-of-protection"
kind = "wondrous"
attunement = true
image = "ring-of-protection.png"

[unidentified]
name = "Plain silver ring"
text = "A smooth silver band. It feels slightly warm."

[[bonus]]
to = "ac"
add = 1
when = ["attuned", "equipped"]

[[bonus]]
to = "save"
add = 1
when = ["attuned", "equipped"]
+++

You gain a +1 bonus to AC and saving throws while wearing this ring.
