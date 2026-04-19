import { Minigame } from './Minigame';

class ForceChallenge extends Minigame {
    constructor() {
        super('Force Challenge', 'Test your force abilities against various challenges!');
    }

    async startChallenge(player) {
        const challenges = this.getChallenges();
        let score = 0;

        for (const challenge of challenges) {
            const result = await this.runChallenge(challenge, player);
            if (result.success) {
                score += result.points;
                player.addExperience(result.experience);
            }
        }

        return this.calculateFinalScore(score);
    }

    getChallenges() {
        return [
            { name: 'Telekinesis Test', points: 10, experience: 5 },
            { name: 'Mind Trick Challenge', points: 15, experience: 10 },
            { name: 'Force Jump Trial', points: 20, experience: 15 },
        ];
    }

    async runChallenge(challenge, player) {
        // Simulate challenge logic here
        const success = Math.random() > 0.3; // 70% chance of success
        return {
            success,
            points: success ? challenge.points : 0,
            experience: challenge.experience,
        };
    }

    calculateFinalScore(score) {
        return `Your final score in the Force Challenge is: ${score}`;
    }
}

export default ForceChallenge;