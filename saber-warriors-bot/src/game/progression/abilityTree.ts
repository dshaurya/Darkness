export interface Ability {
    name: string;
    description: string;
    power: number;
    cooldown: number;
}

export interface AbilityNode {
    ability: Ability;
    prerequisites: AbilityNode[];
}

export class AbilityTree {
    private root: AbilityNode;

    constructor(rootAbility: Ability) {
        this.root = {
            ability: rootAbility,
            prerequisites: []
        };
    }

    public addAbility(node: AbilityNode, parentAbility: Ability): void {
        const parentNode = this.findAbilityNode(this.root, parentAbility);
        if (parentNode) {
            parentNode.prerequisites.push(node);
        }
    }

    private findAbilityNode(node: AbilityNode, ability: Ability): AbilityNode | null {
        if (node.ability.name === ability.name) {
            return node;
        }

        for (const prerequisite of node.prerequisites) {
            const foundNode = this.findAbilityNode(prerequisite, ability);
            if (foundNode) {
                return foundNode;
            }
        }

        return null;
    }

    public getAbilities(): Ability[] {
        const abilities: Ability[] = [];
        this.traverse(this.root, abilities);
        return abilities;
    }

    private traverse(node: AbilityNode, abilities: Ability[]): void {
        abilities.push(node.ability);
        for (const prerequisite of node.prerequisites) {
            this.traverse(prerequisite, abilities);
        }
    }
}