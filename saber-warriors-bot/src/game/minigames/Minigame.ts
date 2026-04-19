class Minigame {
    name: string;
    description: string;
    difficulty: number;

    constructor(name: string, description: string, difficulty: number) {
        this.name = name;
        this.description = description;
        this.difficulty = difficulty;
    }

    startGame(): void {
        console.log(`Starting the minigame: ${this.name}`);
        // Additional logic to start the minigame
    }

    endGame(result: boolean): void {
        if (result) {
            console.log(`Congratulations! You completed the minigame: ${this.name}`);
        } else {
            console.log(`Game over! You failed the minigame: ${this.name}`);
        }
        // Additional logic to handle the end of the minigame
    }
}