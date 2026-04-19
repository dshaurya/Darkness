import { unlockableCharacters } from '../characters/unlockableCharacters';
import { Player } from '../../database/models/PlayerProgress';

class UnlockSystem {
    private unlockedCharacters: string[] = [];

    constructor(private player: Player) {}

    unlockCharacter(characterId: string): boolean {
        const character = unlockableCharacters.find(char => char.id === characterId);
        if (character && !this.unlockedCharacters.includes(characterId)) {
            this.unlockedCharacters.push(characterId);
            this.player.unlockedCharacters.push(characterId);
            return true;
        }
        return false;
    }

    getUnlockedCharacters(): string[] {
        return this.unlockedCharacters;
    }

    canUnlockCharacter(characterId: string): boolean {
        return !this.unlockedCharacters.includes(characterId);
    }

    updatePlayerProgress(): void {
        // Logic to update player progress in the database
        // This could involve saving the unlocked characters to the player's profile
    }
}

export default UnlockSystem;