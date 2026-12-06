// 256 visually distinct emojis, one per byte of the session hash. Only colour-by-default emoji are kept,
// so the four safety emojis look the same on every platform.
const SOURCE = `🐶🐱🐭🐹🐰🦊🐻🐼🐨🐯🦁🐮🐷🐸🐵🐔🐧🐦🐤🦆🦅🦉🦇🐺🐗🐴🦄🐝🐛🦋🐌🐞🍎🍌🍇🍉🍓🍒🍑🍍🥝🥥🥑🍆🥕🌽🥦🍄🥜🌰🍞🥐🥨🧀🥚🍳🥞🥓🍗🍔🍟🍕🌭🥪🌮🌯🥗🍿🧂🥫🍱🍘🍙🍚🍛🍜🍝🍠🍢🍣🍤🍥🥮🍡🥟🥠🥡🦀🦞🦐🦑🦪🍦🍧🍨🍩🍪🎂🍰🧁🥧🍫🍬🍭🍮🍯🍼🥛☕🍵🍶🍾🍷🍸🍹🍺🥂🥃🥤🧃🧉🧊🥢🍴🥄🔪🏺🌍🗾🧭🗻🧱🏠🏡🏢🏣🏤🏥🏦🏨🏩🏪🏫🏬🏭🏯🏰💒🗼🗽⛪🕌🛕🕍🕋⛲⛺🌁🌃🌄🌅🌆🌇🌉🎠🎡🎢💈🎪🚂🚃🚄🚅🚆🚇🚈🚉🚊🚝🚞🚋🚌🚍🚎🚐🚑🚒🚓🚔🚕🚖🚗🚘🚙🛻🚚🚛🚜🛵🦽🦼🛺🚲🛴🛹🛼🚏⛽🚨🚥🚦🛑🚧⚓⛵🛶🚤🚢🛫🛬🪂💺🚁🚟🚠🚡🚀🛸🧳⌛⏳⌚⏰🌑🌒🌓🌔🌕🌖🌗🌘🌚🌛🌜🌝🌞🪐⭐🌟🌠🌌⛅🌀🌈☔⚡⛄🔥💧🌊🎃🎄🎆🎇🧨✨🎈🎉🎊`;

export const EMOJI = [...new Intl.Segmenter().segment(SOURCE)]
  .map((s) => s.segment)
  .filter((e) => /^\p{Emoji_Presentation}$/u.test(e))
  .slice(0, 256);
