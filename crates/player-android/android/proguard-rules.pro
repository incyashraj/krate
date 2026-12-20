# R8's rules for the Player's Java side (scripts/package-android.sh release).
#
# The Rust player calls KrateActivity's krate* methods by name over JNI
# (krate_adapter_android: home.rs, menu.rs, java.rs ...). R8 cannot see
# those calls, so every public method of the activity keeps its name.
-keep class tech.krate.player.KrateActivity { public *; }

# Native methods (Web.allowed) are found by their JNI symbol, which spells
# the class and method names.
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}

# The manifest's components (the activity, Restarter, Reminder, Shared)
# are kept by the rules aapt2 writes beside these (--proguard).

# Crash reports in Play Console read with the mapping file this build
# writes (target/android/release/mapping.txt): keep file and line numbers.
-keepattributes SourceFile,LineNumberTable
-renamesourcefileattribute SourceFile
