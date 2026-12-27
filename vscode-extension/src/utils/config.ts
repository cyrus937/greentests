/**
 * Configuration utilities for the GreenTests VS Code extension.
 */

import * as vscode from 'vscode';

export interface GreenTestsConfig {
    serverUrl: string;
    autoIndex: boolean;
    defaultFramework: string;
    searchLimit: number;
}

/** Read the current extension configuration. */
export function getConfig(): GreenTestsConfig {
    const config = vscode.workspace.getConfiguration('greentests');
    return {
        serverUrl: config.get<string>('serverUrl', 'http://127.0.0.1:7654'),
        autoIndex: config.get<boolean>('autoIndex', false),
        defaultFramework: config.get<string>('defaultFramework', 'pytest'),
        searchLimit: config.get<number>('searchLimit', 15),
    };
}

/** Listen for configuration changes. */
export function onConfigChange(callback: (config: GreenTestsConfig) => void): vscode.Disposable {
    return vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration('greentests')) {
            callback(getConfig());
        }
    });
}
