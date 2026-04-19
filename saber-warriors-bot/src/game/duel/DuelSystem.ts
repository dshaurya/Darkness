import { Player } from '../../types';
import { Character } from '../characters/Character';
import { Ability } from './abilities';

export class DuelSystem {
    private player1: Player;
    private player2: Player;

    constructor(player1: Player, player2: Player) {
        this.player1 = player1;
        this.player2 = player2;
    }

    public startDuel(): void {
        console.log(`Duel started between ${this.player1.character.name} and ${this.player2.character.name}`);
        this.duelLoop();
    }

    private duelLoop(): void {
        while (this.player1.health > 0 && this.player2.health > 0) {
            this.playerTurn(this.player1, this.player2);
            if (this.player2.health <= 0) {
                console.log(`${this.player1.character.name} wins!`);
                break;
            }

            this.playerTurn(this.player2, this.player1);
            if (this.player1.health <= 0) {
                console.log(`${this.player2.character.name} wins!`);
                break;
            }
        }
    }

    private playerTurn(attacker: Player, defender: Player): void {
        const attackAbility: Ability = this.selectAbility(attacker.character);
        const damage = this.calculateDamage(attackAbility, attacker.character);
        defender.health -= damage;
        console.log(`${attacker.character.name} attacks ${defender.character.name} for ${damage} damage!`);
    }

    private selectAbility(character: Character): Ability {
        // Logic to select an ability based on character's abilities
        return character.abilities[0]; // Placeholder for ability selection
    }

    private calculateDamage(ability: Ability, character: Character): number {
        // Logic to calculate damage based on ability and character stats
        return ability.baseDamage + character.attack; // Placeholder for damage calculation
    }
}