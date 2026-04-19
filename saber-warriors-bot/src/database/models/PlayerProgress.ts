import { Schema, model } from 'mongoose';

const PlayerProgressSchema = new Schema({
    userId: {
        type: String,
        required: true,
        unique: true
    },
    selectedCharacter: {
        type: String,
        required: true
    },
    experiencePoints: {
        type: Number,
        default: 0
    },
    unlockedCharacters: {
        type: [String],
        default: []
    },
    completedQuests: {
        type: [String],
        default: []
    },
    currentPlanet: {
        type: String,
        default: null
    },
    abilities: {
        type: [String],
        default: []
    }
});

const PlayerProgress = model('PlayerProgress', PlayerProgressSchema);

export default PlayerProgress;