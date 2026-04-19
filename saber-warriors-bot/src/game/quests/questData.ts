export const questData = [
    {
        id: 1,
        title: "The Jedi Trials",
        description: "Complete the Jedi Trials to prove your worth as a Jedi.",
        rewards: {
            experience: 100,
            items: ["Jedi Holocron", "Lightsaber Crystal"]
        },
        requirements: {
            level: 1,
            characters: ["starterCharacter1", "starterCharacter2"]
        },
        objectives: [
            "Defeat the training droids",
            "Meditate at the Jedi Temple",
            "Collect the Jedi Holocron"
        ]
    },
    {
        id: 2,
        title: "The Sith's Shadow",
        description: "Investigate the dark presence on Korriban.",
        rewards: {
            experience: 150,
            items: ["Sith Amulet"]
        },
        requirements: {
            level: 3,
            characters: ["Darth Revan"]
        },
        objectives: [
            "Explore the Valley of the Dark Lords",
            "Defeat the Sith Guardian",
            "Retrieve the Sith Amulet"
        ]
    },
    {
        id: 3,
        title: "The Galactic Conflict",
        description: "Join the battle against the Separatists.",
        rewards: {
            experience: 200,
            items: ["Clone Trooper Armor"]
        },
        requirements: {
            level: 5,
            characters: ["starterCharacter1", "Darth Revan"]
        },
        objectives: [
            "Assist the Clone Troopers",
            "Defeat the Separatist Leader",
            "Secure the area"
        ]
    },
    {
        id: 4,
        title: "The Force Awakens",
        description: "Discover your true potential in the Force.",
        rewards: {
            experience: 250,
            items: ["Force Ability Upgrade"]
        },
        requirements: {
            level: 7,
            characters: ["starterCharacter2", "Darth Revan"]
        },
        objectives: [
            "Train with a Jedi Master",
            "Complete the Force Challenge",
            "Unlock a new Force Ability"
        ]
    }
];