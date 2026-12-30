// The test of the real programs beside each experiment: what ran, where it looked, how it would
// have noticed, and what it leaves open. scripts/evidence.mjs refuses a test that isn't there.
export interface Native {
  /** As `cargo xtask sim integration --suite` knows it. */
  suite: string;
  file: string;
  test: string;
  did: string;
  looked: string;
  /** What shows that the test could have failed. */
  control: string;
  open: string;
}
const E2E = "tests/e2e/tests/";
const APPS = "Two app cores on one machine: no radio, no phone’s operating system.";

export const NATIVE: Record<string, Native> = {
  "platform-change": {
    suite: "client_sessions", file: `${E2E}client_sessions.rs`, test: "a_group_message_whose_answer_was_lost_is_not_doubled",
    did: "The app sends to a private group, and the answer is thrown away. Then it sends again.",
    looked: "In the encrypted store of the sender’s and the reader’s app.",
    control: "After the loss the message is still “Sending”, so the answer was really lost.",
    open: APPS,
  },
  "one-message-two-screens": {
    suite: "invariants", file: `${E2E}invariants.rs`, test: "send_path_device_lists_and_shared_bodies",
    did: "One message goes to all three devices of a person.",
    looked: "In each device’s mailbox, and in what the connection hands over.",
    control: "A send that leaves out one of the devices is refused, and nothing is stored.",
    open: "Whether a phone’s notification appears.",
  },
  "second-thoughts": {
    suite: "client_sessions", file: `${E2E}client_sessions.rs`, test: "reactions_edits_and_deletes_reach_the_other_side",
    did: "One person reacts, the other edits the message and deletes it.",
    looked: "In both apps’ encrypted stores.",
    control: "An attempt to edit someone else’s message is refused.",
    open: APPS,
  },
  "new-laptop": {
    suite: "client_sessions", file: `${E2E}client_sessions.rs`, test: "a_send_meeting_a_device_with_no_keys_yet_waits_and_goes",
    did: "Someone links a laptop that has no keys yet, and gets a message in that moment.",
    looked: "In the sender’s outbox, then on both devices.",
    control: "While the keys are missing the message is “Sending” and in the outbox.",
    open: APPS,
  },
  "lost-ack-one-copy": {
    suite: "sim_parity", file: `${E2E}sim_parity.rs`, test: "a_lost_ack_on_a_phone_offers_twice_and_shows_once",
    did: "The same story through the real delivery service, client and app store: the confirmation is lost with its connection.",
    looked: "At what the service offers and at the rows in the app’s store. Then the simulator tells the same story, and the counts have to agree.",
    control: "The confirmation is counted as lost, and the message is offered a second time.",
    open: "How long a phone takes to come back.",
  },
  "did-it-send": {
    suite: "send_api", file: `${E2E}send_api.rs`, test: "a_send_retried_over_the_websocket_after_http_is_stored_once",
    did: "The same send goes twice, once over each of the two ways to the service, in both orders.",
    looked: "In the mailbox and in the service’s count of repeats.",
    control: "The repeat is counted. The same key for other people is refused.",
    open: "A repeat after the six hours: the simulator has that ending.",
  },
  "out-of-order": {
    suite: "invariants", file: `${E2E}invariants.rs`, test: "inv2_per_device_order_without_gaps_or_duplicates",
    did: "Several people write to one device at once, while its connection is cut in between.",
    looked: "At every number the device is given, over real connections.",
    control: "The connection is dropped in the middle, so part comes live and part from the mailbox.",
    open: "Notices between two servers on different machines.",
  },
  "a-slow-phone": {
    suite: "invariants", file: `${E2E}invariants.rs`, test: "inv5_slow_client_never_slows_anyone_else",
    did: "One device signs in and never reads again, while others go on writing.",
    looked: "At how long the others wait, and at the close code of the slow one.",
    control: "The slow one is closed as too slow, and gets everything after it comes back.",
    open: "Thousands of slow devices on one server.",
  },
  "photo-on-a-weak-link": {
    suite: "client_sessions", file: `${E2E}client_sessions.rs`, test: "a_photo_goes_encrypted_and_arrives_verified",
    did: "A sealed photo goes up, comes down and is checked.",
    looked: "At the bytes the app opens, and at the storage after the last fetch.",
    control: "With another digest the photo is refused before anything of it is used.",
    open: "A connection that breaks in the middle of a part.",
  },
  "a-tap-on-the-shoulder": {
    suite: "send_api", file: `${E2E}send_api.rs`, test: "an_offline_recipient_of_an_http_send_gets_a_push_wake_up",
    did: "A message goes to a device that isn’t connected.",
    looked: "At the wake-up handed to the push service, and at the mailbox.",
    control: "A device that is online gets no wake-up for the same message.",
    open: "Apple’s and Google’s part of the way.",
  },
  "group-video": {
    suite: "calls-harness", file: "tools/calls-harness/src/main.rs", test: "rotation",
    did: "Three devices are in a call with real encrypted video through a media server. One is removed from the group and stays connected.",
    looked: "At the frames each device decodes in 8 seconds after the change.",
    control: "Before the change both others decode the video. After it one still does, so new pictures were sent.",
    open: "Sound was not counted separately, and nobody moved or lost a signal.",
  },
  "a-smaller-group": {
    suite: "client_sessions", file: `${E2E}client_sessions.rs`, test: "group_photos_removals_and_leaving",
    did: "One member is removed from a private group, and another group is left.",
    looked: "At the group’s list of devices on the devices themselves.",
    control: "The removed member’s app reads the group first, and is told of the removal.",
    open: "What a removed member kept from before: nothing takes that back.",
  },
  "start-again": {
    suite: "restore", file: `${E2E}restore.rs`, test: "a_lost_mailbox_is_refilled_by_senders",
    did: "The whole mailbox store is lost and replaced by an empty one.",
    looked: "At what the recipient gets, and in which order.",
    control: "A second test keeps the store: then nothing appears twice.",
    open: "A loss on both sides at once.",
  },
};
