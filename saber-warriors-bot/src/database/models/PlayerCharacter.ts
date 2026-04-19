import { Schema, model } from 'mongoose';

const playerCharacterSchema = new Schema({
    userId: {
        type: String,
        required: true,
    },
    characterName: {
        type: String,
        required: true,
    },
    characterClass: {
        type: String,
        required: true,
    },
    abilities: {
        type: [String],
        default: [],
    },
    level: {
        type: Number,
        default: 1,
    },
    experience: {
        type: Number,
        default: 0,
    },
    unlockedCharacters: {
        type: [String],
        default: [],
    },
    questsCompleted: {
        type: [String],
        default: [],
    },
    currentPlanet: {
        type: String,
        default: 'Tatooine',
    },
});

const PlayerCharacter = model('PlayerCharacter', playerCharacterSchema);

export default PlayerCharacter;