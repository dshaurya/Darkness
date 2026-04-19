import { Player } from '../models/PlayerProgress';

class XPSystem {
    private static instance: XPSystem;

    private constructor() {}

    public static getInstance(): XPSystem {
        if (!XPSystem.instance) {
            XPSystem.instance = new XPSystem();
        }
        return XPSystem.instance;
    }

    public calculateXP(level: number): number {
        return Math.floor(100 * Math.pow(1.5, level - 1));
    }

    public addXP(player: Player, xp: number): void {
        player.currentXP += xp;
        this.checkLevelUp(player);
    }

    private checkLevelUp(player: Player): void {
        const requiredXP = this.calculateXP(player.level);
        if (player.currentXP >= requiredXP) {
            player.level++;
            player.currentXP -= requiredXP;
            this.onLevelUp(player);
        }
    }

    private onLevelUp(player: Player): void {
        // Handle level-up rewards, such as unlocking new abilities or characters
        console.log(`Congratulations ${player.name}, you've reached level ${player.level}!`);
    }
}

export default XPSystem;