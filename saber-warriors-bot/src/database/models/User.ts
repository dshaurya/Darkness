import { Schema, model } from 'mongoose';

const userSchema = new Schema({
    discordId: {
        type: String,
        required: true,
        unique: true
    },
    username: {
        type: String,
        required: true
    },
    starterCharacter: {
        type: String,
        required: true
    },
    unlockedCharacters: {
        type: [String],
        default: []
    },
    progress: {
        type: Object,
        default: {
            level: 1,
            experience: 0,
            questsCompleted: 0
        }
    },
    abilities: {
        type: [String],
        default: []
    },
    inventory: {
        type: [String],
        default: []
    }
});

const User = model('User', userSchema);

export default User;