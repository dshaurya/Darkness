import { Minigame } from './Minigame';

class LightsaberTraining extends Minigame {
    constructor() {
        super();
        this.name = 'Lightsaber Training';
        this.description = 'Hone your lightsaber skills in this training minigame.';
        this.rewardXP = 50;
        this.successRate = 0.75; // 75% chance of success
    }

    async startTraining(player) {
        const success = Math.random() < this.successRate;
        if (success) {
            player.addXP(this.rewardXP);
            return `Congratulations, ${player.name}! You successfully completed the Lightsaber Training and earned ${this.rewardXP} XP!`;
        } else {
            return `Oops, ${player.name}! You need more practice. Try again!`;
        }
    }
}

export default LightsaberTraining;