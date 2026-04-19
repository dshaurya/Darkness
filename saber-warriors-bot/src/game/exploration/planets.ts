export const planets = [
    {
        name: "Tatooine",
        description: "A desert planet known for its twin suns and harsh environment.",
        features: ["Sandstorms", "Tusken Raiders", "Jawa traders"],
        encounters: [
            {
                type: "bandit",
                difficulty: "easy",
                reward: "small amount of credits"
            },
            {
                type: "merchant",
                difficulty: "medium",
                reward: "random item"
            }
        ]
    },
    {
        name: "Coruscant",
        description: "The bustling capital of the Galactic Republic, filled with skyscrapers and diverse cultures.",
        features: ["Cityscape", "Senate Building", "Underworld"],
        encounters: [
            {
                type: "politician",
                difficulty: "medium",
                reward: "information about quests"
            },
            {
                type: "thief",
                difficulty: "hard",
                reward: "valuable item"
            }
        ]
    },
    {
        name: "Hoth",
        description: "An icy planet known for its extreme cold and Rebel Alliance base.",
        features: ["Snowstorms", "Ice Caves", "Wampa"],
        encounters: [
            {
                type: "wildlife",
                difficulty: "hard",
                reward: "rare materials"
            },
            {
                type: "rebel",
                difficulty: "medium",
                reward: "rebel gear"
            }
        ]
    },
    {
        name: "Dagobah",
        description: "A swampy planet rich in the Force, home to Yoda.",
        features: ["Swamps", "Caves", "Dark Side Cave"],
        encounters: [
            {
                type: "force vision",
                difficulty: "medium",
                reward: "new ability"
            },
            {
                type: "creature",
                difficulty: "easy",
                reward: "healing item"
            }
        ]
    },
    {
        name: "Mustafar",
        description: "A volcanic planet with rivers of lava, known for its dark history.",
        features: ["Lava Rivers", "Mines", "Darth Vader's Castle"],
        encounters: [
            {
                type: "dark side user",
                difficulty: "hard",
                reward: "dark side ability"
            },
            {
                type: "miner",
                difficulty: "medium",
                reward: "mining equipment"
            }
        ]
    }
];