# WorldShard — Game Concept (v0.4)

The designer's stated concept, organized, plus the decisions from the question rounds. Nothing here is invented; open points are listed at the end. The order the game gets built in is in `world-design/roadmap.md`.

## Genre and feel
- An exploration and dungeon-based RPG. **Crafting and building are core game loops.**
- The world is made to inspire exploration and settling into a rhythm, with beautiful and unique places in every region.
- Activities: exploring places and dungeons, farming, fishing, town building, sailing, hunting, quests to clear areas.

## Starting out
- Players choose a region to start in and begin in a small village.

## Camera
- Third person by default (you see your clothes, armor and what you're building); first person can be switched on any time.

## Time and survival
- A game day is one real hour: 40 minutes of daylight and 20 of night (decided 2026-11-23), so nights, sleep and weather come around often enough to plan around.
- Players get hot, cold, hungry and tired.
- They dress for the weather or for the fight: warm or cool clothes, heavy or light gear.
- What you wear and carry should matter when you set out on an adventure.

## Death
- You drop your pack where you fell and respawn at your bed or village; your carried items wait there until you go back and recover them.

## Progression
- **Gear only.** No character stats or levels: you are as strong as what you make, wear and carry.

## A world you can change (decided 2026-12-07 and 2026-12-08)
- The world is made with the designer's voxel engine. Things look smooth until broken, then break into voxel pieces with flat cut faces.
- Trees, rocks, plants, houses and the ground near the player can be broken and dug (3 m deep for now). What is broken stays that way; nothing grows back.
- Water flows and fills holes, rivers keep running, and lava flows slowly and hardens to rock in water.

## Gathering and tools (decided 2026-12-08)
- Broken pieces are picked up into an inventory by walking over them. First pass: wood, stone and soil.
- Hands work, tools are faster. Until there is crafting, players start with a basic set (first pass: axe, pick and shovel).

## Building
- Players build things piece by piece. A house: lay the foundation, raise the walls, set the windows and doors, and so on. A boat: place each piece and design it board by board.
- Building pieces are predetermined, in different lengths and shapes, and snap together.
- Pieces have different use cases, materials and properties. Wood behaves differently from glass, and so on.
- **Structures need support and take stress:** pieces need support from below; weight, wind and storms break weak spots; each material has its own strength.
- Material and architecture matter for surviving the weather.
- **Placing** comes with these snap-together pieces (Phase 4); there are no simple grid blocks before then (decided 2026-12-08).

## Elements and machines
- Wind, steam, flowing water and fire: elements that make things move or work.

## Crafting: weapons, armor, tools, items
- Weapons, armor and other pieces are crafted by players.
- Swords (and every tool and item) are made of editable, connectable pieces: parts are crafted, then connected together, with some control over size and shape.
- Rare or well-refined materials change an item's strength or properties.
- Heavy and light weapons.

## Magic (light)
- Used for healing, fast travel and item enchanting.
- **Casting a spell costs stamina.** Crystals and essences (found materials and places) power enchanting.
- Spells are learned from villagers or found as tomes.
- **Fast travel is a craftable item** that takes you to places you've been.

## Villagers and regions
- Each region's native people have their own crafts and needs.
- NPCs trade, give quests, and can move into player-built towns.

## Creatures
- Animals and creatures to hunt, harvest and fight.
- Regular animals can be tamed; monsters can only be fought and harvested.

## Sea and weather
- The sea has waves and other water effects, so sailing is its own challenge. The waves run through the voxel engine's water: gentle swells for now (first pass: under a metre), bigger with storms (decided 2026-12-08).
- Islands in the ocean to sail to.
- Storms and harsh weather to overcome. Storms can damage structures, ships and wagons.

## Players and platforms
- Up to 10 players sharing a world (future goal).
- Hosting: one player's game hosts and friends join (free). An always-on server can come later.
- More than a web app: a game for PC and phone. Development and testing mainly on an iPad Pro (and an iPhone 11).
- The Home Screen web app covers the iPad until release; the paid Apple app comes at release (Phase 15).

## Open points
- Still to ask, each at the start of its roadmap phase: combat style, how deep the element simulation goes, what tamed animals do, how dungeons are made (hand-built vs generated), which spells there are, player-vs-player, trading between players.
