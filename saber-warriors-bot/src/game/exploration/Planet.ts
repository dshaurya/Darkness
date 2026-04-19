class Planet {
    name: string;
    description: string;
    features: string[];
    encounters: string[];

    constructor(name: string, description: string, features: string[], encounters: string[]) {
        this.name = name;
        this.description = description;
        this.features = features;
        this.encounters = encounters;
    }

    getDetails(): string {
        return `Planet: ${this.name}\nDescription: ${this.description}\nFeatures: ${this.features.join(', ')}\nEncounters: ${this.encounters.join(', ')}`;
    }

    addEncounter(encounter: string): void {
        this.encounters.push(encounter);
    }

    removeEncounter(encounter: string): void {
        this.encounters = this.encounters.filter(e => e !== encounter);
    }
}