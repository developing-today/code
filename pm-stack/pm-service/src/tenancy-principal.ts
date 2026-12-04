import type { Role } from './front-door.ts';
import type { D1DatabaseLike } from './tenant-store/d1.ts';

export type IdentityDoor = 'github' | 'google' | 'microsoft' | 'devtoday';

export interface LivePrincipalResolvers {
  resolveAccountId(providerSub: string): Promise<string | null>;
  loadRoles(accountId: string, bindingId: string): Promise<Role[]>;
}

export function createD1LivePrincipalResolver(
  _database: D1DatabaseLike,
  _door: IdentityDoor,
): LivePrincipalResolvers {
  return {
    async resolveAccountId() {
      return null;
    },
    async loadRoles() {
      return [];
    },
  };
}
