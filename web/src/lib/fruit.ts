// 256 safety tokens: 32 fruits x 8 colours. One byte of the session hash picks one token,
// so four tokens carry 32 bits. Always shown as words, so it can be read aloud.
export const FRUITS = [
  'Apple',
  'Pear',
  'Cherry',
  'Banana',
  'Grape',
  'Lemon',
  'Orange',
  'Strawberry',
  'Watermelon',
  'Pineapple',
  'Kiwi',
  'Peach',
  'Plum',
  'Coconut',
  'Mango',
  'Blueberry',
  'Lime',
  'Fig',
  'Pomegranate',
  'Raspberry',
  'Apricot',
  'Papaya',
  'Avocado',
  'Melon',
  'Dragonfruit',
  'Lychee',
  'Passionfruit',
  'Starfruit',
  'Persimmon',
  'Blackberry',
  'Cranberry',
  'Guava',
] as const;
export const COLOURS = ['Red', 'Orange', 'Yellow', 'Green', 'Teal', 'Blue', 'Purple', 'Pink'] as const;

export interface FruitToken {
  fruit: (typeof FRUITS)[number];
  colour: (typeof COLOURS)[number];
  label: string;
}

export const tokenFor = (byte: number): FruitToken => {
  const fruit = FRUITS[byte & 31];
  const colour = COLOURS[byte >> 5];
  return { fruit, colour, label: `${colour} ${fruit}` };
};
