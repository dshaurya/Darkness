import { Planet } from './Planet';
import { Encounter } from './Encounter'; // Assuming there's an Encounter class defined elsewhere

class EncounterSystem {
    private encounters: Encounter[];

    constructor() {
        this.encounters = [];
    }

    public addEncounter(encounter: Encounter): void {
        this.encounters.push(encounter);
    }

    public getRandomEncounter(): Encounter | null {
        if (this.encounters.length === 0) {
            return null;
        }
        const randomIndex = Math.floor(Math.random() * this.encounters.length);
        return this.encounters[randomIndex];
    }

    public initiateEncounter(player: any, planet: Planet): void {
        const encounter = this.getRandomEncounter();
        if (encounter) {
            // Logic to handle the encounter with the player
            console.log(`Encounter initiated on ${planet.name}: ${encounter.description}`);
            // Further logic to resolve the encounter
        } else {
            console.log(`No encounters available on ${planet.name}.`);
        }
    }
}

export default EncounterSystem;