export interface Ability {
    name: string;
    description: string;
    damage: number;
    cooldown: number;
}

export const abilities: Ability[] = [
    {
        name: "Lightsaber Slash",
        description: "A quick slash with your lightsaber, dealing damage to the opponent.",
        damage: 15,
        cooldown: 2,
    },
    {
        name: "Force Push",
        description: "Push your opponent back, dealing damage and stunning them for a turn.",
        damage: 10,
        cooldown: 5,
    },
    {
        name: "Dodge",
        description: "Evade the next attack, reducing damage taken.",
        damage: 0,
        cooldown: 3,
    },
    {
        name: "Force Choke",
        description: "Choke your opponent, dealing damage and preventing them from using abilities for one turn.",
        damage: 20,
        cooldown: 6,
    },
    {
        name: "Darth Revan's Dark Side Strike",
        description: "Unleash a powerful strike infused with dark side energy, dealing massive damage.",
        damage: 30,
        cooldown: 8,
    },
];