// Link files for the macOS frameworks that the window uses, so that it can be built without Apple's SDK:
//   node release/macstubs.mjs NEW_FOLDER
// Each names a library of macOS and the symbols taken from it, nothing more. After an update of tao, wry or muda the
// linker names what is missing here.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const UMBRELLA = "ApplicationServices Carbon".split(" ");
const words = (text) => text.trim().split(/\s+/).filter(Boolean);
const FRAMEWORKS = {
  AppKit: [...words(`
    NSAboutPanelOptionApplicationIcon NSAboutPanelOptionApplicationName NSAboutPanelOptionApplicationVersion
    NSAboutPanelOptionCredits NSAboutPanelOptionVersion NSAppKitVersionNumber NSFilenamesPboardType`), ...words(`
    AddTemplate Advanced BluetoothTemplate BookmarksTemplate Caution ColorPanel ColumnViewTemplate Computer
    EnterFullScreenTemplate Everyone ExitFullScreenTemplate FlowViewTemplate Folder FolderBurnable FolderSmart
    FollowLinkFreestandingTemplate FontPanel GoLeftTemplate GoRightTemplate HomeTemplate IChatTheaterTemplate
    IconViewTemplate Info InvalidDataFreestandingTemplate LeftFacingTriangleTemplate ListViewTemplate
    LockLockedTemplate LockUnlockedTemplate MenuMixedStateTemplate MenuOnStateTemplate MobileMe
    MultipleDocuments Network PathTemplate PreferencesGeneral QuickLookTemplate RefreshFreestandingTemplate
    RefreshTemplate RemoveTemplate RevealFreestandingTemplate RightFacingTriangleTemplate ShareTemplate
    SlideshowTemplate SmartBadgeTemplate StatusAvailable StatusNone StatusPartiallyAvailable StatusUnavailable
    StopProgressFreestandingTemplate StopProgressTemplate TrashEmpty TrashFull User UserAccounts UserGroup
    UserGuest`).map((n) => "NSImageName" + n)],
  ApplicationServices: words(`
    CGDisplayCreateUUIDFromDisplayID TransformProcessType`),
  Carbon: words(`
    LMGetKbdType TISCopyCurrentKeyboardLayoutInputSource TISGetInputSourceProperty UCKeyTranslate
    kTISPropertyUnicodeKeyLayoutData`),
  CoreFoundation: words(`
    CFAbsoluteTimeGetCurrent CFDataGetBytePtr CFRelease CFRunLoopAddObserver CFRunLoopAddSource
    CFRunLoopAddTimer CFRunLoopGetMain CFRunLoopObserverCreate CFRunLoopSourceCreate CFRunLoopSourceSignal
    CFRunLoopTimerCreate CFRunLoopTimerSetNextFireDate CFRunLoopWakeUp kCFRunLoopCommonModes`),
  CoreGraphics: words(`
    CGAcquireDisplayFadeReservation CGDisplayBounds CGDisplayCapture CGDisplayFade CGDisplayModeRelease
    CGDisplayModeRetain CGDisplayPixelsHigh CGDisplayPixelsWide CGDisplayRelease CGDisplaySetDisplayMode
    CGGetActiveDisplayList CGMainDisplayID CGReleaseDisplayFadeReservation
    CGRestorePermanentDisplayConfiguration CGShieldingWindowLevel`),
  CoreVideo: [],
  Foundation: words(`
    NSUserActivityTypeBrowsingWeb`),
  WebKit: [],
};
const OBJC = words(`
    sel_getName sel_registerName
    OBJC_EHTYPE_id class_addIvar class_addMethod class_addProtocol class_getInstanceVariable class_getName
    class_isMetaClass ivar_getOffset objc_alloc objc_allocateClassPair objc_autoreleasePoolPop
    objc_autoreleasePoolPush objc_autoreleaseReturnValue objc_begin_catch objc_destroyWeak objc_disposeClassPair
    objc_end_catch objc_getClass objc_getProtocol objc_initWeak objc_loadWeakRetained objc_msgSend
    objc_msgSendSuper objc_msgSend_stret objc_registerClassPair objc_release objc_retain
    objc_retainAutoreleasedReturnValue object_getClass`);

const file = (install, symbols) => `--- !tapi-tbd
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '${install}'
current-version: 1
compatibility-version: 1
exports:
  - targets: [ x86_64-macos, arm64-macos ]
    symbols: [ ${symbols.map((s) => `'_${s}'`).join(", ")} ]
...
`;
const out = process.argv[2];
mkdirSync(join(out, "usr/lib"), { recursive: true });
mkdirSync(join(out, "usr/include"), { recursive: true });
writeFileSync(join(out, "usr/lib/libobjc.tbd"), file("/usr/lib/libobjc.A.dylib", OBJC));
for (const [name, symbols] of Object.entries(FRAMEWORKS)) {
  const folder = join(out, "System/Library/Frameworks", name + ".framework");
  mkdirSync(folder, { recursive: true });
  const version = ["CoreFoundation", "CoreGraphics", "CoreVideo", "WebKit", ...UMBRELLA].includes(name) ? "A" : "C";
  writeFileSync(join(folder, name + ".tbd"), file(`/System/Library/Frameworks/${name}.framework/Versions/${version}/${name}`, symbols));
}
