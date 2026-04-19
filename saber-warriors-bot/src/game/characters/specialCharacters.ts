export interface SpecialCharacter {
    name: string;
    abilities: string[];
    description: string;
}

export const specialCharacters: SpecialCharacter[] = [
    {
        name: "Darth Revan",
        abilities: [
            "Force Lightning",
            "Lightsaber Mastery",
            "Battle Meditation"
        ],
        description: "A legendary Sith Lord known for his mastery of the Force and lightsaber combat. Darth Revan can manipulate the battlefield with his strategic mind and powerful abilities."
    }
];