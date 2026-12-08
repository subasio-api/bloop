// 256 short, distinct, easy-to-say words: each word carries 8 bits of the room password.
// net/src/pair_code.rs reads this file too (the words between the backticks) for pairing codes.
export const WORDS = `
acorn alpha amber anchor apple arrow aspen atlas autumn badge bamboo banjo barley basil beacon beach
berry birch bison blaze bloom bluff bongo boulder brave breeze brick brook bubble buffalo bugle butter
cabin cactus camel candle canyon carbon cargo carrot castle cedar cello cherry chess cider cinder circus
citrus clover cobalt cocoa comet copper coral cosmic cotton cougar coyote crane crater cricket crystal cupcake
dahlia daisy delta denim desert diesel dingo dolphin domino dragon drum dune eagle echo eclipse elbow
ember emerald engine falcon fable fern fiddle fig flamingo flint fossil fox frost gadget galaxy garnet
gecko geyser ginger glacier globe goblin gopher granite grape gravel guitar gull hammock harbor hazel hedge
helium hermit hickory honey hornet husky igloo indigo iris island ivory jaguar jasper jelly jester jigsaw
juniper kayak kettle kiwi koala lagoon lantern laser lava lemon lily lime linen lizard llama lobster
lotus lunar lynx magnet mango maple marble meadow melon mercury meteor mint mirror mocha monsoon moose
mosaic moss motor muffin nectar needle nickel ninja noodle nova nugget oak oasis ocean olive onyx
opal orbit orchid otter owl oyster paddle panda papaya parrot peach pebble pelican pepper piano pickle
pilot pine pixel planet plum polar pony poppy prism pudding puffin pumpkin quartz quill rabbit radar
radish raven reef rhino ribbon river robin rocket ruby saffron salmon sapphire saturn scarlet shadow shark
sherbet silver sketch sloth snow sonic sparrow spice spruce squid star storm sugar summit sunset swan
tango thistle thunder tiger timber toast topaz tornado tulip tundra turtle velvet violet walnut yeti zebra
`
  .trim()
  .split(/\s+/);
