import { pbkdf2, randomBytes, timingSafeEqual } from 'node:crypto';
import { promisify } from 'node:util';
import _ from 'lodash';
import * as db from '../db';
import type { Row } from '../db';
import { handleValidateReg, mapToUserWhenEmpty } from '../util/mapper';
import { wordStartPattern } from '../util/searchQuery';

const pbkdf2Async = promisify(pbkdf2);
const randomBytesAsync = promisify(randomBytes);

const authTypes = ['github', 'twitter', 'facebook', 'google', 'apple', 'alibaba', 'alibabacn'];
const LEGACY_PASSWORD_ITERATIONS = 10000;
const PASSWORD_ITERATIONS = 210000;
const PASSWORD_HASH_PREFIX = 'pbkdf2$';
const PASSWORD_KEY_LENGTH = 64;
const SALT_BYTES = 16;
const DUMMY_SALT = Buffer.alloc(SALT_BYTES, 0x5a);

const prop = [
  'id',
  'userName',
  'firstName',
  'lastName',
  'birthday',
  'phone',
  'gender',
  'locale',
  'facebookId',
  'googleId',
  'appleId',
  'alibabaId',
  'pictureUrl',
  'fbUpdatedTime',
  'fbVerified',
  'googleVerified',
  'about',
  'email',
  'password',
  'role',
  'provider',
  'salt',
  'websiteUrl',
  'defaultFilterSpanPreference',
  'themePreference',
  'localePreference',
  'showCardStockPrices',
  'remindBeforeStart',
  'locationLatitude',
  'locationLongitude',
  'locationName',
  'locationFromDevice',
  'emailVerifiedDateTime',
  'utcCreatedDateTime',
  'utcUpdatedDateTime',
  'utcDeletedDateTime',
];

// What any endpoint may send back about a user. Never the password hash or salt.
export const pickUserProps = [
  'id',
  'userName',
  'firstName',
  'lastName',
  'birthday',
  'phone',
  'about',
  'email',
  'role',
  'provider',
  'pictureUrl',
  'defaultFilterSpanPreference',
  'themePreference',
  'localePreference',
  'showCardStockPrices',
  'remindBeforeStart',
  'locationLatitude',
  'locationLongitude',
  'locationName',
  'locationFromDevice',
  'emailVerifiedDateTime',
];

// What somebody may change about themselves through the generic patch route.
// Without this, every truthy property in the model's own list is writable
// straight from the request body - `role` included.
export const patchableUserProps = ['userName', 'firstName', 'lastName', 'birthday', 'phone', 'about', 'email'];

// Which unique index (0046) a failed insert or update hit: another live
// account already has this email or @handle. Null for any other error.
export function takenField(err: unknown): 'email' | 'userName' | null {
  const { code, constraint } = (err ?? {}) as { code?: string; constraint?: string };
  if (code !== '23505') return null;
  if (constraint === 'User_email_key') return 'email';
  if (constraint === 'User_userName_key') return 'userName';
  return null;
}

// The 409 body for takenField: `code` for the forms to translate, `message`
// in English for API clients.
export function takenBody(field: 'email' | 'userName') {
  return field === 'email'
    ? { code: 'emailTaken', message: 'An account with this email already exists.' }
    : { code: 'handleTaken', message: 'This user handle is taken.' };
}

export default class User {
  [key: string]: any;
  declare id: number;
  declare userName: string;
  declare email: string;
  declare role: string;
  declare birthday: string | null | undefined;
  declare phone: string | null | undefined;
  declare provider: string;
  declare password: string | null | undefined;
  declare salt: string | null | undefined;
  declare pictureUrl: string | null | undefined;
  declare defaultFilterSpanPreference: string | null | undefined;
  declare themePreference: string | null | undefined;
  declare localePreference: string | null | undefined;
  declare showCardStockPrices: boolean | undefined;
  // A browser alert 15 minutes before a watched pin starts, too (0084).
  declare remindBeforeStart: boolean | undefined;
  // The default location (0066): a rounded point and the geocoder's name for
  // it, or all null; see src/lib/location.ts.
  declare locationLatitude: number | null | undefined;
  declare locationLongitude: number | null | undefined;
  declare locationName: string | null | undefined;
  declare locationFromDevice: boolean | undefined;
  // When the email was confirmed (0071), or null while it is not.
  declare emailVerifiedDateTime: Date | string | null | undefined;

  constructor(user?: Row | null) {
    if (user) {
      this.set(user);
    }
  }

  set(user: Row): this {
    if (!user) {
      throw new Error('User cannot set value of arg');
    }
    for (const key of prop) {
      this[key] = user[key];
    }
    return this;
  }

  // Copies only the truthy values over.
  patchSet(user: Row): this {
    for (const key of prop) {
      if (user[key]) {
        this[key] = user[key];
      }
    }
    return this;
  }

  // Whether password matches the stored hash. Supports both current versioned
  // PBKDF2-SHA512 hashes (`pbkdf2$210000$<base64>`) and legacy 10,000-iteration
  // hashes, transparently upgrading legacy hashes on successful sign-in.
  async authenticate(password: string): Promise<boolean> {
    if (!this.password || !password || password.length > 256) {
      return false;
    }
    let iterations = LEGACY_PASSWORD_ITERATIONS;
    let storedBase64 = String(this.password);
    if (storedBase64.startsWith(PASSWORD_HASH_PREFIX)) {
      const parts = storedBase64.split('$');
      const parsed = Number(parts[1]);
      if (parts.length !== 3 || !Number.isInteger(parsed) || parsed < LEGACY_PASSWORD_ITERATIONS) {
        return false;
      }
      iterations = parsed;
      storedBase64 = parts[2];
    }
    const rawHash = await this.derivePasswordBase64(password, iterations);
    if (!rawHash) {
      return false;
    }
    const a = Buffer.from(rawHash);
    const b = Buffer.from(storedBase64);
    const ok = a.length === b.length && timingSafeEqual(a, b);
    if (ok && iterations < PASSWORD_ITERATIONS && this.id != null) {
      try {
        const nextSalt = (await randomBytesAsync(SALT_BYTES)).toString('base64');
        this.salt = nextSalt;
        const upgraded = await this.encryptPassword(password);
        if (upgraded) {
          this.password = upgraded;
          await db.query(`UPDATE "User" SET "password" = $1, "salt" = $2 WHERE "id" = $3`, [upgraded, nextSalt, this.id]);
        }
      } catch {
        // Keep login working even if opportunistic hash upgrade fails.
      }
    }
    return ok;
  }

  static async dummyAuthenticate(password: string): Promise<void> {
    await pbkdf2Async((password || 'x').slice(0, 256), DUMMY_SALT, PASSWORD_ITERATIONS, PASSWORD_KEY_LENGTH, 'sha512');
  }

  private async derivePasswordBase64(password: string, iterations: number): Promise<string | null> {
    if (!password || !this.salt) {
      return null;
    }
    const key = await pbkdf2Async(
      password,
      Buffer.from(this.salt, 'base64'),
      iterations,
      PASSWORD_KEY_LENGTH,
      'sha512',
    );
    return key.toString('base64');
  }

  async encryptPassword(password: string): Promise<string | null> {
    const raw = await this.derivePasswordBase64(password, PASSWORD_ITERATIONS);
    return raw ? `${PASSWORD_HASH_PREFIX}${PASSWORD_ITERATIONS}$${raw}` : null;
  }

  // Replaces a plain-text password on the object with its hash and a new salt.
  private async hashPassword() {
    if (!this.password) {
      return;
    }
    if (!this.password.length && authTypes.indexOf(this.provider) === -1) {
      throw new Error('Invalid password');
    }
    this.salt = (await randomBytesAsync(SALT_BYTES)).toString('base64');
    this.password = await this.encryptPassword(this.password);
  }

  // save and update always rehash the password they carry.
  async save() {
    await this.hashPassword();
    return createUser(this);
  }

  // Inserts a backed-up user as-is: password is already a hash with its salt.
  // A seed from before 0071 carries no emailVerifiedDateTime at all, and those
  // accounts predate the check, so they count as confirmed (null is kept).
  restore() {
    if (this.emailVerifiedDateTime === undefined) this.emailVerifiedDateTime = this.utcCreatedDateTime || new Date();
    return createUser(this);
  }

  // Confirms the email, but only while it is still the address the link was
  // sent to. Whether it changed anything: false for a stale link.
  async markEmailVerified(email: string): Promise<boolean> {
    const rows = await db.query(
      `UPDATE "User" SET "emailVerifiedDateTime" = COALESCE("emailVerifiedDateTime", now())
       WHERE "id" = $1 AND "email" = $2 AND "utcDeletedDateTime" IS NULL
       RETURNING "emailVerifiedDateTime"`,
      [this.id, email],
    );
    if (!rows.length) return false;
    this.emailVerifiedDateTime = rows[0].emailVerifiedDateTime;
    return true;
  }

  async update() {
    await this.hashPassword();
    return updateUser(this);
  }

  patchWithoutPassword() {
    return updateUser(this);
  }

  // A soft delete.
  async delete() {
    const rows = await db.query(
      `UPDATE "User" SET "utcDeletedDateTime" = now() WHERE "id" = $1 RETURNING "utcDeletedDateTime"`,
      [this.id],
    );
    const utcDeletedDateTime = rows.length ? rows[0].utcDeletedDateTime : undefined;
    this.utcDeletedDateTime = utcDeletedDateTime;
    return { utcDeletedDateTime, user: this };
  }

  // Removes the row outright.
  async adminDelete() {
    await db.query(`DELETE FROM "User" WHERE "id" = $1`, [this.id]);
    this.utcDeletedDateTime = undefined;
    return { user: this };
  }

  pick(properties: string[]): Row {
    return _.pick(this, properties);
  }

  toJSON(): Row {
    return _.omitBy(this, _.isNull);
  }

  static getById(id: number | string) {
    return getOne('"id" = $1', id);
  }

  static getByFacebookId(facebookId: string) {
    return getOne('"facebookId" = $1', facebookId);
  }

  static getByGoogleId(googleId: string) {
    return getOne('"googleId" = $1', googleId);
  }

  static getByAppleId(appleId: string) {
    return getOne('"appleId" = $1', appleId);
  }

  static getByAlibabaId(alibabaId: string) {
    return getOne('"alibabaId" = $1', alibabaId);
  }

  static getByEmail(email: string | undefined) {
    return getOne('"email" = $1', email);
  }

  static getUserByUserName(handle: string) {
    return getOne('"userName" = $1', handle);
  }
}

// Every lookup loads the whole row. An update writes every column from the
// loaded object, so a lookup that left a column out would clear it on the
// next save. Endpoints pick what they send (pickUserProps), so loading more
// exposes nothing.
const USER_COLUMNS = [
  'id', 'userName', 'firstName', 'lastName', 'birthday', 'phone', 'gender', 'locale', 'facebookId', 'googleId', 'appleId', 'alibabaId',
  'pictureUrl', 'fbUpdatedTime', 'fbVerified', 'googleVerified', 'about', 'email', 'password',
  'role', 'provider', 'salt', 'websiteUrl', 'defaultFilterSpanPreference', 'themePreference', 'localePreference', 'showCardStockPrices', 'remindBeforeStart',
  'locationLatitude', 'locationLongitude', 'locationName', 'locationFromDevice', 'emailVerifiedDateTime',
  'utcCreatedDateTime', 'utcUpdatedDateTime',
];

// The editable columns, in the order create and update bind them.
const WRITE_COLUMNS = [
  'userName', 'firstName', 'lastName', 'birthday', 'phone', 'gender', 'locale', 'facebookId', 'googleId', 'appleId', 'alibabaId',
  'pictureUrl', 'fbUpdatedTime', 'fbVerified', 'googleVerified', 'about', 'email',
  'password', 'provider', 'role', 'salt', 'websiteUrl',
  'locationLatitude', 'locationLongitude', 'locationName', 'locationFromDevice',
];

function value(v: unknown) {
  return v === undefined ? null : v;
}

// birthday is a `date` (0058), and the empty string a cleared form field
// sends is not one, so an empty birthday is written as a null. An empty phone
// (0065) is "not given" too, and its CHECK would refuse the empty string.
// The location's name has a length CHECK too (0066), and its "follows the
// device" flag is a boolean with a default, never written as null.
function writeValue(user: User, column: string) {
  if (column === 'locationFromDevice') return user.locationFromDevice !== false;
  return column === 'birthday' || column === 'phone' || column === 'locationName' ? user[column] || null : value(user[column]);
}

// pg hands a bare `date` back as the server's own local midnight, which in a
// zone ahead of UTC is the day before. Day columns are read as day keys, as
// the pins' dates are (0042).
function selectColumn(column: string) {
  return column === 'birthday' ? `to_char("birthday", 'YYYY-MM-DD') AS "birthday"` : `"${column}"`;
}

async function createUser(user: User) {
  const columns = WRITE_COLUMNS.concat(['defaultFilterSpanPreference', 'themePreference', 'localePreference', 'showCardStockPrices', 'remindBeforeStart', 'emailVerifiedDateTime', 'utcCreatedDateTime', 'utcUpdatedDateTime', 'utcDeletedDateTime']);
  const values = WRITE_COLUMNS.map((c) => writeValue(user, c))
    // utcUpdatedDateTime has always been written from utcCreatedDateTime.
    .concat([
      value(user.defaultFilterSpanPreference),
      value(user.themePreference),
      value(user.localePreference),
      // A boolean with a default: never written as null.
      user.showCardStockPrices !== false,
      user.remindBeforeStart === true,
      value(user.emailVerifiedDateTime),
      user.utcCreatedDateTime || new Date(),
      value(user.utcCreatedDateTime),
      value(user.utcDeletedDateTime),
    ]);

  const hasId = user.id != null;
  if (hasId) {
    columns.unshift('id');
    values.unshift(user.id);
  }

  const rows = await db.query(
    `
    INSERT INTO "User" (${columns.map((c) => `"${c}"`).join(', ')})
    VALUES (${values.map((_v, i) => `$${i + 1}`).join(', ')})
    RETURNING "id"`,
    values,
  );
  user.id = rows[0].id;
  // An explicit id (seeding) does not advance the identity sequence.
  if (hasId) {
    await db.query(`SELECT setval(pg_get_serial_sequence('"User"', 'id'), GREATEST((SELECT MAX("id") FROM "User"), 1))`);
  }
  return { user };
}

async function updateUser(user: User) {
  // Written from whatever the object carries, so every caller has to load the
  // row before updating it or a saved preference is cleared.
  const columns = WRITE_COLUMNS.concat('defaultFilterSpanPreference', 'themePreference', 'localePreference', 'showCardStockPrices', 'remindBeforeStart');
  const values = WRITE_COLUMNS.map((c) => writeValue(user, c)).concat(
    user.defaultFilterSpanPreference || null,
    user.themePreference || null,
    user.localePreference || null,
    user.showCardStockPrices !== false,
    user.remindBeforeStart === true,
    user.id,
  );

  await db.query(
    `
    UPDATE "User"
    SET ${columns.map((c, i) => `"${c}" = $${i + 1}`).join(',\n        ')},
        -- A new address has to be confirmed again. SET reads the row as it
        -- was, so "email" here is the old one; citext ignores a change of case.
        "emailVerifiedDateTime" = CASE WHEN "email" IS DISTINCT FROM $${columns.indexOf('email') + 1} THEN NULL ELSE "emailVerifiedDateTime" END,
        "utcUpdatedDateTime" = now()
    WHERE "id" = $${values.length}`,
    values,
  );
  return { user };
}

// Resolves { user } for the live (not soft-deleted) row matching where, or
// { user: undefined }. userName and email are citext, so those lookups ignore case.
async function getOne(where: string, param: unknown): Promise<{ user: User | undefined }> {
  const rows = await db.query(
    `
    SELECT ${USER_COLUMNS.map(selectColumn).join(', ')}
    FROM "User"
    WHERE ${where} AND "utcDeletedDateTime" IS NULL`,
    [param],
  );
  return { user: rows.length ? new User(rows[0]) : undefined };
}

export class Users {
  // Every live user, oldest first, trimmed to properties. Still User
  // instances, so nulls drop out of the JSON as they do for one user.
  // When every account was created, deleted ones included, for the admin
  // sign-up statistics.
  static async listCreated(): Promise<{ utcCreatedDateTime: Date; deleted: boolean }[]> {
    return db.query(`
    SELECT "utcCreatedDateTime", "utcDeletedDateTime" IS NOT NULL AS "deleted"
    FROM "User"
    ORDER BY "utcCreatedDateTime"`);
  }

  // Per live user, for the admin list's sorts: the live pins they created, the
  // pin views they made signed in, and the views their live pins got from
  // anyone. PinView counts a viewer once per pin per UTC day ("u:<id>" when
  // signed in, "v:<visitor>" otherwise).
  static async activityCounts(): Promise<Map<number, { pinsCreated: number; pinsViewed: number; viewsReceived: number }>> {
    const rows = await db.query<{ id: number; pinsCreated: number; pinsViewed: number; viewsReceived: number }>(`
    SELECT "u"."id",
           COALESCE("p"."n", 0)::integer AS "pinsCreated",
           COALESCE("v"."n", 0)::integer AS "pinsViewed",
           COALESCE("r"."n", 0)::integer AS "viewsReceived"
    FROM "User" "u"
    LEFT JOIN (SELECT "userId", COUNT(*) AS "n" FROM "Pin" WHERE "utcDeletedDateTime" IS NULL GROUP BY "userId") "p"
      ON "p"."userId" = "u"."id"
    LEFT JOIN (SELECT "viewer", COUNT(*) AS "n" FROM "PinView" WHERE "viewer" LIKE 'u:%' GROUP BY "viewer") "v"
      ON "v"."viewer" = 'u:' || "u"."id"
    LEFT JOIN (
      SELECT "Pin"."userId", COUNT(*) AS "n"
      FROM "PinView" JOIN "Pin" ON "Pin"."id" = "PinView"."pinId"
      WHERE "Pin"."utcDeletedDateTime" IS NULL
      GROUP BY "Pin"."userId"
    ) "r" ON "r"."userId" = "u"."id"
    WHERE "u"."utcDeletedDateTime" IS NULL`);
    return new Map(rows.map(({ id, ...counts }) => [id, counts]));
  }

  // Pin authors with a word of their handle starting with the typed text (a
  // leading "@" typed or not), most pins first, for the search suggestions.
  // Only accounts with live pins: their user: search finds something, and a
  // reader who never posted is not listed to strangers.
  static suggest(text: string, limit: number) {
    const handle = text.trim().replace(/^@+/, '');
    if (!handle) return Promise.resolve([]);
    return db.query<{ userName: string; pictureUrl: string | null; count: number }>(
      `
      SELECT "User"."userName", "User"."pictureUrl", COUNT(*)::integer AS "count"
      FROM "User"
        INNER JOIN "Pin" ON "Pin"."userId" = "User"."id" AND "Pin"."utcDeletedDateTime" IS NULL
      WHERE "User"."utcDeletedDateTime" IS NULL AND "User"."userName" ~* $1
      GROUP BY "User"."id"
      ORDER BY 3 DESC, 1
      LIMIT $2`,
      [wordStartPattern(handle), limit],
    );
  }

  static async getAll(properties: string[]): Promise<User[]> {
    const rows = await db.query(`
    SELECT ${USER_COLUMNS.map(selectColumn).join(', ')}
    FROM "User"
    WHERE "utcDeletedDateTime" IS NULL
    ORDER BY "id"`);
    return rows.map((row) => new User(new User(row).pick(properties)));
  }
}

// A social login's profile, mapped onto an existing user's empty fields (or a
// new user). handle is the @name picked on the sign-up page before leaving for
// the provider, used only when the user has none yet.
type ProfileMapping = Record<string, string>;

function mapProfile(mapping: ProfileMapping, inUser: User | undefined, profile: unknown, handle?: string) {
  const user = new User(inUser);
  const updatedFields = mapToUserWhenEmpty(mapping, profile, user);

  if (!user.userName && handle && handle.length > 1 && handleValidateReg.test(handle.substring(1))) {
    user.userName = handle;
    updatedFields.push({ userName: handle });
  }
  return { user, updatedFields };
}

// Profiles are normalised to the passport shape ({ id, name: { givenName,
// familyName }, emails: [{ value, verified }], photos: [{ value }], _json }),
// which these paths were written against.
export function facebookMapper(inUser: User | undefined, profile: unknown, handle?: string) {
  return mapProfile(
    {
      facebookId: 'id',
      firstName: 'name.givenName',
      lastName: 'name.familyName',
      locale: '_json.locale',
      pictureUrl: 'photos[0].value',
      fbVerified: '_json.verified',
      email: 'emails[0].value',
      gender: 'gender',
      fbUpdatedTime: '_json.updated_time',
      about: 'about',
    },
    inUser,
    profile,
    handle,
  );
}

// Apple shares less than the others: no picture, no locale, and a name only
// on the very first authorisation.
export function appleMapper(inUser: User | undefined, profile: unknown, handle?: string) {
  return mapProfile(
    {
      appleId: 'id',
      firstName: 'name.givenName',
      lastName: 'name.familyName',
      email: 'emails[0].value',
    },
    inUser,
    profile,
    handle,
  );
}

// Alibaba Cloud shares a name (or login name) and an id, never an email, a
// picture or a locale. The whole display name goes in firstName: there is no
// given/family split to read.
export function alibabaMapper(inUser: User | undefined, profile: unknown, handle?: string) {
  return mapProfile(
    {
      alibabaId: 'id',
      firstName: 'name.givenName',
      lastName: 'name.familyName',
      email: 'emails[0].value',
    },
    inUser,
    profile,
    handle,
  );
}

export function googleMapper(inUser: User | undefined, profile: unknown, handle?: string) {
  return mapProfile(
    {
      googleId: 'id',
      firstName: 'name.givenName',
      lastName: 'name.familyName',
      locale: '_json.locale',
      pictureUrl: 'photos[0].value',
      googleVerified: 'emails[0].verified',
      email: 'emails[0].value',
    },
    inUser,
    profile,
    handle,
  );
}
